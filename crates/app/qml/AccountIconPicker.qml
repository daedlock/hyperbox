import QtQuick
import QtQuick.Dialogs
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// The account's icon (AccountIconPicker README, Settings › Accounts › account › Icon): a trigger in
// the Select field's look with the account's glyph (first letter, library icon, or photo), and a
// popover with a search over the icon library and a grid of 32 px cells: the first letter, photo
// actions (saved photo, choose image, fetch from Gravatar while it is on, remove photo), then the
// suggested icons, or the results of a search. `search(query)` answers with [{ name, label, path }]
// (MailService.searchIcons); `chosen(name)` fires on a pick ("" for the first letter). The popover
// keeps one height in every state, so it does not jump while you type.
Item {
    id: root

    property int tone: 1
    // The chosen icon: its name and path data; both empty for the first letter.
    property string icon
    property string iconPath
    property string iconLabel
    property string letter
    property string accountName
    // Active photo URL (non-empty when the photo is the currently chosen mark).
    property url avatar
    // Stored photo URL (stays non-empty while a photo is saved, even when a letter or icon is active).
    property url savedAvatar
    property bool avatarFetching: false
    // Gravatar photos are on (General): the Fetch cell shows.
    property bool gravatar: true
    property var search: query => []
    readonly property alias popover: popover
    readonly property alias trigger: trigger
    readonly property alias field: field
    readonly property alias cells: cells
    // The cell the keyboard is on while the field has the focus; -1 for none.
    property int active: -1

    readonly property bool photoActive: avatar.toString().length > 0
    readonly property bool hasSavedPhoto: savedAvatar.toString().length > 0
    readonly property string triggerLabel: photoActive ? qsTr("Photo") : icon === "" ? qsTr("First letter") : iconLabel

    signal chosen(string name)
    signal photoChosen()
    signal photoFileChosen(string file)
    signal photoFetchRequested()
    signal photoRemoved()

    // The first letter and photo actions, then the suggestions (no query), or the results.
    readonly property var entries: {
        const leading = []
        if (field.text.trim() === "") {
            leading.push({ name: "", label: qsTr("First letter (%1)").arg(letter), path: "" })
            if (root.hasSavedPhoto)
                leading.push({ name: ":photo", label: qsTr("Photo"), path: "" })
            leading.push({ name: ":choose", label: qsTr("Choose image…"), path: "", actionIcon: "image" })
            if (root.gravatar) {
                leading.push({ name: ":fetch", label: root.avatarFetching ? qsTr("Fetching photo…") : qsTr("Fetch photo from Gravatar"), path: "", actionIcon: "download" })
            }
            if (root.hasSavedPhoto)
                leading.push({ name: ":remove", label: qsTr("Remove photo"), path: "", actionIcon: "trash" })
        }
        return leading.concat(popover.opened ? search(field.text) : [])
    }
    readonly property int columns: 8

    implicitWidth: trigger.implicitWidth
    implicitHeight: trigger.implicitHeight

    function chosenIndex() {
        const target = root.photoActive ? ":photo" : root.icon
        return Math.max(0, entries.findIndex(e => e.name === target))
    }
    function pick(index) {
        const entry = entries[index]
        if (!entry) return
        if (entry.name === ":photo") {
            popover.accept(":photo")
            root.photoChosen()
            return
        }
        if (entry.name === ":choose") {
            popover.close()
            photoFileDialog.open()
            return
        }
        if (entry.name === ":fetch") {
            if (!root.avatarFetching) root.photoFetchRequested()
            return
        }
        if (entry.name === ":remove") {
            popover.close()
            root.photoRemoved()
            return
        }
        popover.accept(entry.name)
        root.chosen(entry.name)
    }
    function move(step) {
        const last = entries.length - 1
        if (last < 0) return
        active = active < 0 ? chosenIndex() : Math.max(0, Math.min(last, active + step))
    }

    readonly property alias fileDialog: photoFileDialog

    FileDialog {
        id: photoFileDialog
        title: qsTr("Choose an account photo")
        fileMode: FileDialog.OpenFile
        nameFilters: [qsTr("Images (*.png *.jpg *.jpeg *.webp)")]
        onAccepted: root.photoFileChosen(String(selectedFile))
    }

    T.AbstractButton {
        id: trigger
        objectName: "iconTrigger"
        anchors.fill: parent
        implicitWidth: Math.max(160, Math.round(implicitContentWidth + leftPadding + rightPadding))
        implicitHeight: Theme.controlMd
        leftPadding: 12
        rightPadding: 10
        hoverEnabled: true
        focusPolicy: Qt.StrongFocus
        Accessible.role: Accessible.ComboBox
        Accessible.name: qsTr("Icon: %1").arg(root.triggerLabel)
        onClicked: popover.open()
        Keys.onPressed: event => {
            if (event.key === Qt.Key_Down || event.key === Qt.Key_Up || event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
                event.accepted = true
                popover.open()
            }
        }

        contentItem: RowLayout {
            spacing: 8
            AccountMark {
                tone: root.tone
                glyph: true
                iconPath: root.iconPath
                letter: root.letter
                avatar: root.photoActive ? root.avatar : ""
                size: root.photoActive ? 16 : 14
            }
            Label {
                Layout.fillWidth: true
                style: Theme.text.control
                color: Theme.fg
                elide: Text.ElideRight
                text: root.triggerLabel
            }
            Icon {
                name: "chevron-down"
                size: 14
                color: Theme.fgSubtle
                rotation: popover.visible ? 180 : 0
            }
        }

        // The Select field's look (Select.qml, field).
        background: Rectangle {
            readonly property bool showHover: trigger.hovered
            radius: Theme.radiusMd
            color: trigger.down ? Theme.surfaceCardPressed : showHover ? Theme.surfaceCardHover : "transparent"
            border.width: 1
            border.color: popover.visible ? Theme.accentSolid : showHover ? Theme.controlHover : Theme.lineStrong
            StateFade on color { instant: () => trigger.hovered || trigger.down || popover.visible }
            StateFade on border.color { instant: () => trigger.hovered || popover.visible }
            FocusRing {
                visible: trigger.visualFocus
                radius: Theme.radiusMd
            }
        }
    }

    Popover {
        id: popover
        anchor: trigger
        alignRight: true
        label: qsTr("Icon for %1").arg(root.accountName)
        cardWidth: 316
        bodySpacing: 10
        bodyPadding: [10, 10, 10, 10]
        initialFocus: field.input
        onAboutToShow: {
            field.text = ""
            root.active = -1
        }

        // One height in every state: the Suggested state's (three rows and the note).
        ColumnLayout {
            Layout.fillWidth: true
            Layout.preferredHeight: 198
            spacing: 10

            SearchField {
                id: field
                Layout.fillWidth: true
                placeholderText: qsTr("Search icons")
                kbd: ""
                clearable: true
                onTextChanged: root.active = text.trim() === "" ? -1 : 0
                // The arrows move the active cell while the field keeps the focus (the field's own Esc
                // clears the query first; the popover's closes it).
                keyFilter: event => {
                    switch (event.key) {
                    case Qt.Key_Left: if (root.active < 0) return false; root.move(-1); return true
                    case Qt.Key_Right: if (root.active < 0) return false; root.move(1); return true
                    case Qt.Key_Up: root.move(-root.columns); return true
                    case Qt.Key_Down: root.move(root.columns); return true
                    case Qt.Key_Home: if (root.active < 0) return false; root.active = 0; return true
                    case Qt.Key_End: if (root.active < 0) return false; root.active = root.entries.length - 1; return true
                    case Qt.Key_Return:
                    case Qt.Key_Enter: root.pick(root.active < 0 ? root.chosenIndex() : root.active); return true
                    }
                    return false
                }
            }

            Label {
                objectName: "iconCaption"
                visible: root.entries.length > 0
                Layout.leftMargin: 2
                style: Theme.text.label
                color: Theme.fgSubtle
                text: field.text.trim() === "" ? qsTr("Suggested")
                    : qsTr("%n icon(s)", "", root.entries.length)
                Accessible.role: Accessible.StaticText
            }

            // The grid: one radiogroup, one tab stop; the arrows move the focus, Space or Enter picks.
            FocusScope {
                id: grid
                Layout.fillWidth: true
                Layout.fillHeight: true
                activeFocusOnTab: root.entries.length > 0
                visible: root.entries.length > 0
                clip: true
                property int current: 0
                onActiveFocusChanged: if (activeFocus) current = root.active >= 0 ? root.active : root.chosenIndex()
                Keys.onPressed: event => {
                    const last = root.entries.length - 1
                    switch (event.key) {
                    case Qt.Key_Left: current = Math.max(0, current - 1); break
                    case Qt.Key_Right: current = Math.min(last, current + 1); break
                    case Qt.Key_Up: current = Math.max(0, current - root.columns); break
                    case Qt.Key_Down: current = Math.min(last, current + root.columns); break
                    case Qt.Key_Home: current = 0; break
                    case Qt.Key_End: current = last; break
                    case Qt.Key_Space:
                    case Qt.Key_Return:
                    case Qt.Key_Enter: root.pick(current); break
                    default: return
                    }
                    event.accepted = true
                }
                Accessible.role: Accessible.Grouping
                Accessible.name: qsTr("Icon")

                Flickable {
                    id: scroller
                    anchors.fill: parent
                    contentHeight: cellGrid.height
                    boundsBehavior: Flickable.StopAtBounds
                    interactive: false
                    WheelScroller { flickable: scroller }
                    Grid {
                        id: cellGrid
                        width: parent.width
                        columns: root.columns
                        columnSpacing: (width - root.columns * 32) / (root.columns - 1)
                        rowSpacing: 4
                        Repeater {
                            id: cells
                            model: root.entries
                            delegate: T.AbstractButton {
                                id: cell
                                required property var modelData
                                required property int index
                                readonly property bool isAction: modelData.name === ":choose" || modelData.name === ":fetch" || modelData.name === ":remove"
                                readonly property bool isChosen: !isAction && (root.photoActive ? modelData.name === ":photo" : modelData.name === root.icon)
                                readonly property bool lit: hovered && root.active < 0 || root.active === index
                                width: 32
                                height: 32
                                hoverEnabled: true
                                focusPolicy: Qt.NoFocus
                                Accessible.role: isAction ? Accessible.Button : Accessible.RadioButton
                                Accessible.name: modelData.label
                                Accessible.checked: isChosen
                                onHoveredChanged: if (hovered) root.active = -1
                                onClicked: root.pick(index)
                                contentItem: Item {
                                    AccountMark {
                                        visible: cell.modelData.name === ""
                                        anchors.centerIn: parent
                                        tone: root.tone
                                        glyph: true
                                        letter: root.letter
                                        size: 18
                                    }
                                    Avatar {
                                        visible: cell.modelData.name === ":photo"
                                        anchors.centerIn: parent
                                        size: 20
                                        name: root.accountName
                                        photoSource: root.savedAvatar
                                    }
                                    Spinner {
                                        objectName: "fetchSpinner"
                                        visible: cell.modelData.name === ":fetch" && root.avatarFetching
                                        anchors.centerIn: parent
                                        size: 14
                                        decorative: true
                                    }
                                    Icon {
                                        visible: cell.isAction && !(cell.modelData.name === ":fetch" && root.avatarFetching)
                                        anchors.centerIn: parent
                                        name: cell.modelData.actionIcon ?? ""
                                        size: 16
                                        color: cell.modelData.name === ":remove" ? Theme.danger : cell.lit ? Theme.fg : Theme.fgMuted
                                    }
                                    Icon {
                                        visible: !cell.isAction && cell.modelData.name !== "" && cell.modelData.name !== ":photo"
                                        anchors.centerIn: parent
                                        path: cell.modelData.path
                                        size: 16
                                        color: cell.isChosen ? Theme.accountColor(root.tone) : cell.lit ? Theme.fg : Theme.fgMuted
                                    }
                                }
                                // The chosen cell: the picked-swatch rule (a pressed fill, a 2 px gap and
                                // a 1.5 px fg ring); hover and the active cell: surface-raised-hover.
                                background: Rectangle {
                                    radius: Theme.radiusMd
                                    color: cell.isChosen ? Theme.surfacePressed : cell.lit ? Theme.surfaceRaisedHover : "transparent"
                                    border.width: cell.isChosen ? 1.5 : 0
                                    border.color: Theme.fg
                                    StateFade on color { instant: () => cell.lit || cell.isChosen }
                                    Rectangle {
                                        visible: cell.isChosen
                                        anchors { fill: parent; margins: 1.5 }
                                        radius: Theme.radiusMd - 1.5
                                        color: "transparent"
                                        border.width: 2
                                        border.color: Theme.surfaceRaised
                                    }
                                    FocusRing {
                                        visible: grid.activeFocus && grid.current === cell.index
                                        radius: Theme.radiusMd
                                    }
                                }
                                Tooltip {
                                    visible: cell.hovered
                                    text: cell.modelData.label
                                }
                            }
                        }
                    }
                }
            }

            Label {
                visible: root.entries.length === 0
                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.leftMargin: 2
                verticalAlignment: Text.AlignTop
                wrapMode: Text.WordWrap
                style: Theme.text.row
                color: Theme.fgMuted
                text: qsTr("No icon matches “%1”. Try a word such as home or work.").arg(field.text.trim())
            }

            Label {
                visible: field.text.trim() === ""
                Layout.leftMargin: 2
                style: Theme.text.caption
                color: Theme.fgSubtle
                text: qsTr("Type to search more than 1,500 icons.")
            }
        }
    }
}
