import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// Settings › AI (Hyperbox Screens, page Signatures, section Settings: off, on, looking, missing;
// board SettingsAgents: AgentsOff, AgentsEmpty, AgentsList, AgentsListHover, AgentsPaused).
// AI in Hyperbox (docs/adr/0024): "Use AI in Hyperbox", then the backend and its model; no backend on
// this computer: how to install one. Then "Allow agents to connect", then the agents. Off with no agent:
// what to know before turning it on. On with no agent: "No agents yet" and Connect an agent.
// Agents: one row each (its summary and whether it is connected) and "Connect an agent". Off
// with agents: the rows are paused.
//     AiPage { prefs: …; backends: …; looking: …; looked: …; onLookRequested: …; agents: …; columns: …;
//              allowed: …; onOpenAgent: id => …; onConnectClicked: … }
SettingsPage {
    id: root

    // The choices: { enabled, backend, model } (QtCore Settings in Main.qml). An empty `backend` is the
    // first backend that is ready; an empty `model` is the backend's own default.
    required property QtObject prefs
    // AiBackends.backendsJson parsed, AiBackends.looking and AiBackends.looked.
    property var backends: []
    property bool looking: false
    property bool looked: false
    // A seam for tests: no browser opens.
    property var openUrl: url => Qt.openUrlExternally(url)

    // The backend on show: the chosen one, else the first that is ready, else the first installed.
    readonly property var backend: {
        const chosen = backends.find(t => t.id === prefs.backend)
        if (chosen) return chosen
        return backends.find(t => t.state === "ready")
            ?? backends.find(t => t.state === "signedOut" || t.state === "unknown")
            ?? backends[0] ?? null
    }
    readonly property bool noBackend: looked && backends.length > 0 && backends.every(t => t.state === "missing")
    readonly property alias useAiSwitch: useAiSwitch

    // The backends are found when the page opens and when the switch turns on, never at app start.
    signal lookRequested()
    signal modelsRequested(string backendId)
    function maybeRequestModels() {
        if (visible && prefs.enabled && looked && backend
                && backend.state !== "missing" && backend.state !== "signedOut") {
            modelsRequested(backend.id)
        }
    }
    onVisibleChanged: {
        if (visible && prefs.enabled) lookRequested()
        maybeRequestModels()
    }
    onLookedChanged: maybeRequestModels()
    onBackendChanged: maybeRequestModels()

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
    lede: qsTr("AI in Hyperbox, and the AI agents that can use your mail and calendar.")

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

    function backendHint(state) {
        return state === "ready" ? qsTr("Signed in")
            : state === "signedOut" ? qsTr("Not signed in")
            : state === "missing" ? qsTr("Not found") : ""
    }
    function backendWords(backend) {
        if (backend?.state === "signedOut")
            return qsTr("%1 is not signed in. Sign in to it in a terminal: %2").arg(backend.name).arg(backend.signIn)
        if (backend?.state === "missing")
            return qsTr("Hyperbox cannot find %1 on this computer. Install it, then sign in to it.").arg(backend.name)
        if (backend?.state === "unknown")
            return qsTr("Hyperbox could not check the sign-in of %1. It checks again when you open this page.").arg(backend.name)
        return qsTr("It uses your own sign-in. Hyperbox has no AI account of its own.")
    }

    SettingGroup {
        title: qsTr("AI in Hyperbox")
        subtitle: qsTr("Hyperbox sends the AI tool only what a task needs. For a signature: your name, address, company and logo, and the signature from your sent mail. Never a message.")
        SettingCard {
            SettingRow {
                title: qsTr("Use AI in Hyperbox")
                description: root.prefs.enabled ? qsTr("Hyperbox asks an AI tool on this computer when you ask for it.")
                    : qsTr("Off: Hyperbox sends nothing to an AI tool.")
                Switch {
                    id: useAiSwitch
                    objectName: "useAiSwitch"
                    text: qsTr("Use AI in Hyperbox")
                    hideLabel: true
                    checked: root.prefs.enabled
                    onToggled: {
                        root.prefs.enabled = checked
                        if (checked) root.lookRequested()
                    }
                }
            }
            // No backend on this computer.
            SettingRow {
                objectName: "aiMissingRow"
                visible: root.prefs.enabled && root.noBackend
                title: qsTr("No AI tool on this computer")
                description: qsTr("Install Claude Code, Codex or Antigravity and sign in to it. Hyperbox finds it on its own.")
                leadingSize: 15
                leading: Icon {
                    anchors.centerIn: parent
                    name: "alert"
                    size: 15
                    color: Theme.warning
                }
                Button {
                    objectName: "aiInstallButton"
                    icon.name: "external"
                    text: qsTr("How to install")
                    onClicked: root.openUrl(root.backend?.install ?? "")
                }
            }
            SettingRow {
                objectName: "aiBackendRow"
                visible: root.prefs.enabled && !root.noBackend
                title: qsTr("Tool")
                description: root.backendWords(root.looked ? root.backend : null)
                // The first look: what is on this computer is not known yet.
                RowLayout {
                    objectName: "aiLooking"
                    visible: !root.looked
                    spacing: 8
                    Spinner { size: 14; decorative: true; visible: parent.visible }
                    Label {
                        style: Theme.text.row
                        color: Theme.fgMuted
                        text: qsTr("Looking for AI tools…")
                        Accessible.role: Accessible.StaticText
                    }
                }
                Select {
                    objectName: "aiBackendSelect"
                    visible: root.looked
                    Layout.preferredWidth: Theme.px(240)
                    label: qsTr("Tool")
                    hideLabel: true
                    options: root.backends.map(t => ({ value: t.id, label: t.name, hint: root.backendHint(t.state) }))
                    value: root.backend?.id ?? ""
                    onActivated: v => {
                        if (v === root.backend?.id) return
                        root.prefs.backend = v
                        root.prefs.model = ""
                    }
                }
            }
            SettingRow {
                visible: root.prefs.enabled && !root.noBackend && root.looked
                title: qsTr("Model")
                Select {
                    objectName: "aiModelSelect"
                    Layout.preferredWidth: Theme.px(240)
                    label: qsTr("Model")
                    hideLabel: true
                    options: (root.backend?.models ?? []).map(m => ({ value: m.id, label: m.name }))
                    value: options.some(o => o.value === root.prefs.model) ? root.prefs.model : ""
                    onActivated: v => root.prefs.model = v
                }
            }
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
                description: qsTr("Connect Claude Code, Codex, Antigravity or another agent that uses MCP.")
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
