import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Settings › AI › AI in Hyperbox on the real window in the demo,
// each control clicked as a person does, with fake tools only (AiTools.searchPath is a folder of
// fake `claude` and `codex` scripts, so a real tool is never found or started). Off at start and
// no look at app start; the switch turns it on and the look shows "Looking for AI tools…"; Claude
// Code is signed in and chosen, Codex is not signed in; choosing Codex shows how to sign in and
// its models; a model is stored, and another tool goes back to its default. With no tool on the
// computer: "No AI tool on this computer" and "How to install" opens the install page.
Item {
    id: test
    readonly property bool busy: driver.busy
    onBusyChanged: if (!busy) app.close()
    BookingHarness { id: app }
    function check(ok, what) { app.check(ok, what) }
    function pages() { return app.find(i => i.aiAgents !== undefined && i.openUrl !== undefined) }
    function folder(name) { return String(Qt.resolvedUrl("fake-ai/" + name)).replace(/^file:\/\//, "") }
    function text(t) { return !!app.find(i => i.text === t) }
    function option(select, label) { return app.findIn(select.list.contentItem, i => i.text === label) }
    property string opened

    StepDriver {
        id: driver
        windows: app.main ? [app.main] : []
        timeout: 10000
        steps: [
            { what: "the app is up", until: () => !!app.main && !!app.shell(),
              then: () => {
                  check(!AiTools.looking && !AiTools.looked, "no look at app start")
                  AiTools.searchPath = test.folder("mixed")
                  app.main.openSettingsSection(qsTr("AI"))
              } },
            { what: "AI in Hyperbox is off", until: () => !!app.named("useAiSwitch") && app.settled(app.named("useAiSwitch")),
              then: () => {
                  pages().openUrl = url => test.opened = url
                  check(!pages().ai.enabled && !app.named("useAiSwitch").checked, "off by default")
                  check(text(qsTr("Off: Hyperbox sends nothing to an AI tool.")), "the off line")
                  check(!app.named("aiToolRow") && !app.named("aiMissingRow"), "no tool rows while off")
                  check(!AiTools.looking && !AiTools.looked, "no look while off")
                  app.click(app.named("useAiSwitch"))
              } },
            { what: "it looks for the tools", until: () => !!app.named("aiLooking"),
              then: () => {
                  check(pages().ai.enabled, "the choice is stored")
                  check(AiTools.looking, "a look runs")
                  check(!app.named("aiToolSelect") && !app.named("aiModelSelect"), "no choice before the look")
              } },
            { what: "the tools are found", until: () => !!app.named("aiToolSelect") && app.settled(app.named("aiToolSelect")),
              then: () => {
                  const tool = app.named("aiToolSelect")
                  check(tool.value === "claude", "the signed-in tool shows: " + tool.value)
                  check(tool.items.map(o => o.hint).join(",") === "Signed in,Not signed in", "the hints: " + tool.items.map(o => o.hint))
                  check(app.named("aiToolRow").description === qsTr("It uses your own sign-in. Hyperbox has no AI account of its own."), "the ready line")
                  const model = app.named("aiModelSelect")
                  check(model.value === "" && model.items[0].label === "Default" && model.items.length === 4, "Claude Code's models, Default first")
                  app.click(tool)
              } },
            { what: "the tool list opens", until: () => app.named("aiToolSelect").list?.opened,
              then: () => app.click(option(app.named("aiToolSelect"), "Codex")) },
            { what: "Codex is chosen", until: () => pages().ai.tool === "codex" && !app.named("aiToolSelect").list.visible,
              then: () => {
                  check(app.named("aiToolRow").description === qsTr("Codex is not signed in. Sign in to it in a terminal: codex login"), "how to sign in: " + app.named("aiToolRow").description)
                  const model = app.named("aiModelSelect")
                  check(model.items.some(o => o.value === "gpt-5.5"), "Codex's models")
                  app.click(model)
              } },
            { what: "the model list opens", until: () => app.named("aiModelSelect").list?.opened,
              then: () => app.click(option(app.named("aiModelSelect"), "GPT-5.5")) },
            { what: "the model is stored", until: () => pages().ai.model === "gpt-5.5" && !app.named("aiModelSelect").list.visible,
              then: () => {
                  check(app.named("aiModelSelect").value === "gpt-5.5", "the model shows")
                  app.click(app.named("aiToolSelect"))
              } },
            { what: "the tool list opens again", until: () => app.named("aiToolSelect").list.opened,
              then: () => app.click(option(app.named("aiToolSelect"), "Claude Code")) },
            { what: "Claude Code with its default model", until: () => pages().ai.tool === "claude" && !app.named("aiToolSelect").list.visible,
              then: () => {
                  check(pages().ai.model === "" && app.named("aiModelSelect").value === "", "another tool starts at its default")
                  AiTools.searchPath = test.folder("none")
                  app.click(app.named("useAiSwitch"))
              } },
            { what: "off again", until: () => !pages().ai.enabled && !app.named("aiToolRow"),
              then: () => app.click(app.named("useAiSwitch")) },
            { what: "no tool on this computer", until: () => !!app.named("aiMissingRow") && app.settled(app.named("aiMissingRow")),
              then: () => {
                  check(!app.named("aiToolRow") && !app.named("aiModelSelect"), "no tool or model rows")
                  check(text(qsTr("Install Claude Code or Codex and sign in to it. Hyperbox finds it on its own.")), "what to do")
                  app.click(app.named("aiInstallButton"))
              } },
            { what: "the install page opens", until: () => test.opened !== "",
              then: () => check(test.opened === "https://code.claude.com/docs/en/setup", "Claude Code's install page: " + test.opened) },
        ]
    }
}
