import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// Settings › AI (Hyperbox Screens, board SettingsAgents: AgentsOff, AgentsEmpty, AgentsList,
// AgentsListHover, AgentsPaused): "Allow agents to connect", then the agents. Off with no agent:
// what to know before turning it on. On with no agent: "No agents yet" and Connect an agent.
// Agents: one row each (its summary and whether it is connected) and "Connect an agent". Off
// with agents: the rows are paused.
//     AiPage { agents: …; columns: …; allowed: …; onOpenAgent: id => …; onConnectClicked: … }
SettingsPage {
    id: root

    // Agents.agentsJson and Agents.columnsJson, parsed.
    property var agents: []
    property var columns: []
    property bool allowed: false

    readonly property alias allowSwitch: allowSwitch
    readonly property alias agentList: agentList

    signal allowChanged(bool allowed)
    signal openAgent(real id)
    signal connectClicked()

    title: qsTr("AI")
    lede: qsTr("AI agents on this computer can use your mail and calendar, with only the access you allow.")

    AgentWords { id: words; columns: root.columns }

    // A fact before turning agents on: an icon, its title and its line.
    component Fact: SettingRow {
        id: fact
        property string icon
        leading: Icon {
            anchors.centerIn: parent
            name: fact.icon
            size: 15
            color: Theme.fgMuted
        }
    }

    SettingGroup {
        title: qsTr("Agent access")
        SettingCard {
            SettingRow {
                title: qsTr("Allow agents to connect")
                description: root.allowed ? qsTr("Agents use Hyperbox through MCP while Hyperbox runs, also in the background.")
                    : qsTr("No agent can use Hyperbox. Agents use it through MCP.")
                Switch {
                    id: allowSwitch
                    objectName: "allowAgentsSwitch"
                    text: qsTr("Allow agents to connect")
                    hideLabel: true
                    checked: root.allowed
                    onToggled: root.allowChanged(checked)
                }
            }
        }
    }

    SettingGroup {
        visible: root.allowed || root.agents.length > 0
        title: qsTr("Agents")
        subtitle: !root.allowed ? qsTr("Turn on Allow agents to connect to let them connect again.") : ""
        SettingCard {
            id: agentList
            objectName: "agentList"
            // No agent yet.
            SettingRow {
                visible: root.agents.length === 0
                title: qsTr("No agents yet")
                description: qsTr("Connect Claude Code, Codex or another agent that uses MCP.")
                leading: AgentTile { anchors.fill: parent }
                Button {
                    objectName: "connectFirstAgent"
                    variant: "primary"
                    text: qsTr("Connect an agent")
                    onClicked: root.connectClicked()
                }
            }
            Repeater {
                model: root.agents
                delegate: SettingRow {
                    id: agentRow
                    required property var modelData
                    objectName: "agentRow"
                    title: modelData.name
                    description: words.summary(modelData)
                    clickable: true
                    paused: !root.allowed
                    onClicked: root.openAgent(modelData.id)
                    leading: AgentTile { anchors.fill: parent }
                    RowLayout {
                        spacing: 6
                        Icon {
                            visible: root.allowed && agentRow.modelData.connected
                            name: "check"
                            size: 14
                            color: Theme.fgSubtle
                        }
                        Label {
                            style: Theme.text.caption
                            color: root.allowed && agentRow.modelData.connected ? Theme.fgSubtle : Theme.fgMuted
                            text: !root.allowed ? qsTr("Paused")
                                : agentRow.modelData.connected ? qsTr("Connected")
                                : agentRow.modelData.used > 0 ? qsTr("Not connected") : qsTr("Waiting to connect")
                        }
                    }
                }
            }
            SettingAddRow {
                visible: root.agents.length > 0
                objectName: "connectAgent"
                text: qsTr("Connect an agent")
                onClicked: root.connectClicked()
            }
        }
    }

    // Off with no agent: before turning it on; on with no agent: how agents use Hyperbox.
    SettingGroup {
        visible: root.agents.length === 0
        title: root.allowed ? qsTr("How agents use Hyperbox") : qsTr("Before you turn it on")
        SettingCard {
            Fact {
                icon: "eye"
                title: qsTr("The agent’s AI provider sees what it reads")
                description: qsTr("Mail and events that an agent reads go to its model’s company, such as Anthropic or OpenAI.")
            }
            Fact {
                icon: "people"
                title: qsTr("You choose for each account")
                description: qsTr("An agent sees only the accounts and actions that you allow here.")
            }
            Fact {
                icon: "send"
                title: qsTr("Nothing leaves without you")
                description: qsTr("Messages, invitations, answers and event changes for guests wait for your approval.")
            }
            Fact {
                icon: "lock"
                title: qsTr("Some things stay yours")
                description: qsTr("No agent can add or remove an account, read a password or change these settings.")
            }
        }
    }
}
