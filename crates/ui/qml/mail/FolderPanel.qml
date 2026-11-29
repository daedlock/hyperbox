import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// The folder list beside the rail, 248 px: pinned folders on top (Unified Inbox, Outbox, Drafts…),
// then each account's folders under its dot, name and address. It scrolls when it is long.
// FolderPanel {
//     pinned: [{ name: qsTr("Unified Inbox"), icon: "inbox", count: 2, current: true }]
//     accounts: [{ tone: 1, name: "Gmail", address: "…", folders: [{ name: "Work" }, { name: "Clients", child: true }] }]
//     onFolderClicked: folder => …
// }
// Tab or Up and Down move between folders; Enter or Space opens one.
T.Control {
    id: root

    // [{ name, icon, count, current }]
    property var pinned: []
    // [{ tone, name, address, folders: [{ name, icon, count, current, child }] }]
    property var accounts: []

    // The model entry of the folder that was chosen.
    signal folderClicked(var folder)

    // Pinned folders, then each account's heading and folders, as one list.
    readonly property var entries: {
        const list = pinned.map(f => ({ folder: f }))
        for (const a of accounts) {
            list.push({ account: a })
            for (const f of a.folders) list.push({ folder: f })
        }
        return list
    }

    // Moves keyboard focus to the folder `step` rows from `item`, if there is one.
    function moveFocus(item, step) {
        const folders = column.children.filter(c => c.item instanceof FolderItem).map(c => c.item)
        const next = folders[folders.indexOf(item) + step]
        if (next) next.forceActiveFocus(Qt.TabFocusReason)
    }

    implicitWidth: 248 // .hb-folders: width 248px
    implicitHeight: Math.round(implicitContentHeight + topPadding + bottomPadding)
    Layout.fillHeight: true
    Layout.preferredWidth: 248
    Layout.minimumWidth: 248
    Layout.maximumWidth: 248
    // .hb-folders: padding 10px 6px; the 10 px scroll with the folders (column margins).
    topPadding: 0
    bottomPadding: 0
    leftPadding: 6
    rightPadding: 6
    Accessible.role: Accessible.Pane
    Accessible.name: qsTr("Folders")

    background: Rectangle {
        color: Theme.surface
    }

    contentItem: Flickable {
        implicitHeight: column.implicitHeight
        contentHeight: column.implicitHeight
        clip: true
        boundsBehavior: Flickable.StopAtBounds

        // .hb-folders: a column, gap 1px.
        ColumnLayout {
            id: column
            anchors { left: parent.left; right: parent.right }
            spacing: 1

            Item { implicitHeight: 10 - column.spacing }

            Repeater {
                model: root.entries
                delegate: Loader {
                    id: entry
                    required property var modelData
                    Layout.fillWidth: true
                    sourceComponent: modelData.account ? heading : folder

                    Component {
                        id: folder
                        FolderItem {
                            icon.name: entry.modelData.folder.icon ?? "folder"
                            text: entry.modelData.folder.name
                            count: entry.modelData.folder.count ?? 0
                            current: entry.modelData.folder.current ?? false
                            child: entry.modelData.folder.child ?? false
                            onClicked: root.folderClicked(entry.modelData.folder)
                            Keys.onUpPressed: root.moveFocus(this, -1)
                            Keys.onDownPressed: root.moveFocus(this, 1)
                        }
                    }

                    // .hb-folders__acct: padding 14px 10px 6px, gap 8px, 500 12px/16px; the name in
                    // fg-muted, the address in fg-subtle.
                    Component {
                        id: heading
                        RowLayout {
                            spacing: 8
                            Accessible.role: Accessible.Heading
                            Accessible.name: entry.modelData.account.name + ", " + entry.modelData.account.address
                            AccountMark {
                                Layout.topMargin: 14
                                Layout.bottomMargin: 6
                                Layout.leftMargin: 10
                                tone: entry.modelData.account.tone
                            }
                            Label {
                                Layout.topMargin: 14
                                Layout.bottomMargin: 6
                                style: Theme.text.labelSm
                                color: Theme.fgMuted
                                text: entry.modelData.account.name
                            }
                            Label {
                                Layout.topMargin: 14
                                Layout.bottomMargin: 6
                                Layout.rightMargin: 10
                                Layout.fillWidth: true
                                Layout.minimumWidth: 0
                                style: Theme.text.labelSm
                                color: Theme.fgSubtle
                                elide: Text.ElideRight
                                text: entry.modelData.account.address
                            }
                        }
                    }
                }
            }

            Item { implicitHeight: 10 - column.spacing }
        }
    }
}
