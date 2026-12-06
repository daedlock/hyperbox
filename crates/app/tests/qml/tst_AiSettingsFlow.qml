import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Settings › AI on the real window in the demo, each control
// clicked as a person does: turn on "Allow agents to connect", Connect an agent (Claude Code),
// the command holds a new key and the binary's path, Close; the list shows the agent waiting to
// connect; its page changes a box through the agent store and back; "Make a new key" shows a
// new command with another key; "Remove agent" (after its dialog) empties the list.
Item {
    id: test
    readonly property bool busy: driver.busy
    onBusyChanged: if (!busy) app.close()
    BookingHarness { id: app }
    function check(ok, what) { app.check(ok, what) }
    function pages() { return app.find(i => i.sectionPages !== undefined && i.openAgent !== undefined) }
    function agents() { return JSON.parse(Agents.agentsJson) }
    property string firstKey
    property string firstCommand

    StepDriver {
        id: driver
        windows: app.main ? [app.main] : []
        timeout: 8000
        steps: [
            { what: "the app is up", until: () => !!app.main && !!app.shell(), then: () => app.main.openSettingsSection(qsTr("AI")) },
            { what: "Settings › AI is off", until: () => !!app.named("allowAgentsSwitch") && app.settled(app.named("allowAgentsSwitch")),
              then: () => {
                  check(!Agents.allowed && !app.named("allowAgentsSwitch").checked, "agent access is off by default")
                  check(!!app.find(i => i.text === qsTr("Before you turn it on")), "the facts before turning it on")
                  app.click(app.named("allowAgentsSwitch"))
              } },
            { what: "agents may connect", until: () => Agents.allowed && !!app.named("connectFirstAgent"),
              then: () => app.click(app.named("connectFirstAgent")) },
            { what: "Connect an agent", until: () => !!app.named("makeCommand"),
              then: () => {
                  check(pages().connectPage.kind === "claude", "Claude Code is chosen first")
                  check(pages().connectPage.table.preset === "read", "Read only to start")
                  app.click(app.named("makeCommand"))
              } },
            { what: "the command shows", until: () => !!app.named("agentCommand") && app.named("agentCommand").value !== "",
              then: () => {
                  const command = app.named("agentCommand").value
                  test.firstCommand = command
                  test.firstKey = command.split(" ").pop()
                  check(command.startsWith("claude mcp add hyperbox -- /") && command.indexOf(" mcp --key hbk_") > 0, "the command: " + command)
                  check(test.agents().length === 1 && test.agents()[0].name === "Claude Code", "the agent is made")
                  check(Agents.agentsJson.indexOf(test.firstKey) < 0, "the key is never in the agents' data")
                  app.click(app.named("closeCommand"))
              } },
            { what: "the list shows it", until: () => !!app.named("agentRow") && app.settled(app.named("agentRow")),
              then: () => {
                  check(app.named("agentRow").title === "Claude Code", "its row")
                  check(!!app.find(i => i.text === qsTr("Waiting to connect")), "it waits to connect")
                  app.click(app.named("agentRow"))
              } },
            { what: "its page", until: () => !!app.named("makeNewKey"),
              then: () => {
                  const account = String(JSON.parse(Agents.columnsJson)[0].id)
                  check(!test.agents()[0].access.accounts[account].includes("trash"), "Delete is off to start")
                  app.click(app.named("box:trash/" + account))
              } },
            { what: "the box is saved and shows", until: () => test.agents()[0].access.accounts[String(JSON.parse(Agents.columnsJson)[0].id)].includes("trash"),
              then: () => {
                  check(app.named("box:trash/" + String(JSON.parse(Agents.columnsJson)[0].id)).checked, "the box shows the saved access")
                  app.click(app.named("makeNewKey"))
              } },
            { what: "a new command", until: () => !!app.named("agentCommand") && app.named("agentCommand").visible && app.named("agentCommand").value !== test.firstCommand,
              then: () => {
                  check(app.named("agentCommand").value.split(" ").pop() !== test.firstKey, "a new key")
                  app.click(app.named("closeCommand"))
              } },
            { what: "back on the list", until: () => !!app.named("agentRow") && app.settled(app.named("agentRow")), then: () => app.click(app.named("agentRow")) },
            { what: "remove", until: () => !!app.named("removeAgent"), then: () => app.click(app.named("removeAgent")) },
            { what: "the dialog asks", until: () => pages().agentPage.removeDialog.opened,
              then: () => app.click(app.all(i => i.clicked !== undefined && i.text === qsTr("Remove agent") && i.visible).pop()) },
            { what: "the agent is gone", until: () => test.agents().length === 0 && !!app.named("connectFirstAgent"),
              then: () => check(!app.named("agentRow"), "no row") },
        ]
    }
}
