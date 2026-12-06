import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// Settings › AI › one agent (Hyperbox Screens, board SettingsAgents: AgentPage, AgentPreset,
// AgentFocus, AgentBulk, AgentOne, AgentPagePaused, AgentRemove, AgentNarrow): "‹ AI", its
// mark, name and state, then Access (the access table), Recent activity (30 days, with Undo
// and Open) and Connection (a new key, remove). While agent access is off, a card on top says
// so and turns it on.
//     AgentPage { agent: …; columns: …; allowed: …; onAccessEdited: access => … }
SettingsPage {
    id: root

    // One entry of Agents.agentsJson.
    required property var agent
    property var columns: []
    property bool allowed: true
    // Agents.loadActivity's lines for this agent.
    property var activity: []
    property bool allActivity: false

    readonly property alias table: table
    readonly property alias removeDialog: removeDialog
    readonly property alias newKeyButton: newKey

    signal accessEdited(var access)
    signal allowClicked()
    signal newKeyClicked()
    signal removeConfirmed()
    signal undoClicked(real activity)
    signal openClicked(string target)
    signal moreActivity()

    back: qsTr("AI")
    title: agent.name
    heading: AgentTile { size: 40 }
    ledeContent: [
        Icon {
            visible: root.allowed && root.agent.connected
            name: "check"
            size: 14
            color: Theme.success
        },
        Label {
            Layout.fillWidth: true
            style: Theme.text.row
            color: Theme.fgSubtle
            elide: Text.ElideRight
            text: [!root.allowed ? qsTr("Paused") : root.agent.connected ? qsTr("Connected") : root.agent.used > 0 ? qsTr("Not connected") : qsTr("Waiting to connect"),
                   words.lastUse(root.agent)].join(" · ")
        }
    ]

    AgentWords { id: words; columns: root.columns }

    SettingGroup {
        visible: !root.allowed
        SettingCard {
            SettingRow {
                status: "warning"
                title: qsTr("Agent access is off")
                description: qsTr("%1 cannot connect while agent access is off. This setting is for all agents.").arg(root.agent.name)
                Button {
                    objectName: "turnOnAgentAccess"
                    text: qsTr("Turn on agent access")
                    onClicked: root.allowClicked()
                }
            }
        }
    }

    SettingGroup {
        title: qsTr("Access")
        subtitle: qsTr("Changes apply at once. Hyperbox asks you before anything goes to other people.")
        AgentAccessTable {
            id: table
            Layout.fillWidth: true
            columns: root.columns
            access: root.agent.access
            flickable: root.flickable
            onEdited: (access, note) => root.accessEdited(access)
        }
    }

    SettingGroup {
        visible: root.activity.length > 0
        title: qsTr("Recent activity")
        subtitle: qsTr("Hyperbox keeps 30 days of what each agent did.")
        SettingCard {
            objectName: "agentActivity"
            Repeater {
                model: root.allActivity ? root.activity : root.activity.slice(0, 4)
                delegate: SettingRow {
                    id: line
                    required property var modelData
                    title: modelData.text
                    description: [modelData.accounts, words.ago(modelData.at)].filter(s => s !== "").join(" · ")
                    leading: Icon {
                        anchors.centerIn: parent
                        name: line.modelData.icon
                        size: 15
                        color: Theme.fgMuted
                    }
                    Button {
                        visible: line.modelData.undoable
                        objectName: "activityUndo"
                        size: "sm"
                        text: qsTr("Undo")
                        Accessible.name: qsTr("Undo: %1").arg(line.modelData.text)
                        onClicked: root.undoClicked(line.modelData.id)
                    }
                    Button {
                        visible: !line.modelData.undoable && (line.modelData.open ?? "") !== "" && !line.modelData.undone
                        objectName: "activityOpen"
                        size: "sm"
                        text: qsTr("Open")
                        Accessible.name: qsTr("Open: %1").arg(line.modelData.text)
                        onClicked: root.openClicked(line.modelData.open)
                    }
                }
            }
            SettingAddRow {
                visible: !root.allActivity && root.activity.length > 4
                objectName: "showAllActivity"
                icon.name: "clock"
                text: qsTr("Show all activity")
                onClicked: root.moreActivity()
            }
        }
    }

    SettingGroup {
        title: qsTr("Connection")
        SettingCard {
            SettingRow {
                title: qsTr("Key")
                description: qsTr("Made on %1. A new key stops the old command.").arg(new Date(root.agent.keyMade).toLocaleDateString(Format.locale, "MMMM d"))
                Button {
                    id: newKey
                    objectName: "makeNewKey"
                    text: qsTr("Make a new key")
                    onClicked: root.newKeyClicked()
                }
            }
            SettingRow {
                title: qsTr("Remove %1").arg(root.agent.name)
                description: qsTr("It loses access at once. You can connect it again later.")
                Button {
                    objectName: "removeAgent"
                    variant: "danger"
                    text: qsTr("Remove agent")
                    onClicked: removeDialog.open()
                }
            }
        }
    }

    Dialog {
        id: removeDialog
        title: qsTr("Remove %1?").arg(root.agent.name)
        body: qsTr("%1 loses access to your mail and calendar at once. Hyperbox keeps its activity for 30 days. To use it again, connect it with a new command.").arg(root.agent.name)
        confirmText: qsTr("Remove agent")
        danger: true
        onAccepted: root.removeConfirmed()
    }
}
