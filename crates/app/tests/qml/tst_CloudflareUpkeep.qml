// env: HYPERBOX_DEMO_STATE=cloudflare-mailbox
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"
import "../../../ui/tests/support/reveal.js" as Scroll

// Run by crates/app/tests/qml.rs. The mailbox of an account in the real Settings: its version, the
// update, one that went back, and the removal, with the ways in, the keys, what a stop leaves, and
// the way back to the account's page. The demo service: the test sends the answers of Cloudflare.
Item {
    id: test
    readonly property bool busy: driver.busy

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function find(item, text) {
        for (const c of item.children) {
            if (c.visible && c.clicked !== undefined && c.text === text) return c
            const found = find(c, text)
            if (found) return found
        }
        return null
    }
    function click(item) {
        check(item && item.visible && item.enabled, "clickable: " + (item ? item.text : "null"))
        if (!item) return
        if (flow) {
            // A press of its own, not the second one of a double click.
            pages.pressed.stop()
            flow.ensureVisible(item)
        } else Scroll.reveal(item)
        events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function key(k) {
        pages?.pressed.stop()
        events.keyClick(k, Qt.NoModifier, -1)
    }
    function type(text) {
        for (const c of text) events.keyClickChar(c, Qt.NoModifier, -1)
    }
    TestEvent { id: events }
    Main { id: main }

    readonly property var settings: main.contentItem.children[0].children.find(c => c.item && c.item.removeDialog)?.item ?? null
    readonly property var sections: settings ? settings.pages : null
    readonly property var page: sections ? sections.accountPage : null
    readonly property var flow: sections?.children.find(c => c.item?.cloudflare)?.item ?? null
    readonly property var pages: flow ? flow.cloudflare : null
    readonly property var account: JSON.parse(MailService.accountsJson).find(a => a.mailbox) ?? null

    // The page made this call, and it goes on running: the demo's own answer, which can come while a
    // key still runs, is taken back.
    property string lastCall: ""
    function runs(call) {
        pages.setup.stop()
        check(lastCall === call, "the page calls " + call + ", got " + lastCall)
        if (pages.running === call) return
        pages.start(call, pages.runs)
        pages.halted = false
    }
    Connections {
        target: test.pages
        function onRunningChanged() { if (test.pages.running !== "") test.lastCall = test.pages.running }
    }
    function answer(call, signal, json) {
        runs(call)
        pages.setup[signal](JSON.stringify(json))
    }
    function shows(view) { return flow !== null && flow.settled && flow.view === "cloudflare/" + view && !pages.working }
    function runsOn(view) { return flow !== null && flow.settled && flow.view === "cloudflare/" + view && pages.working }
    function onPage() { return flow === null && page.visible && !sections.stack.busy }
    // From the field of the token to the call for the plan.
    function giveToken(plan) {
        type("example-token")
        key(Qt.Key_Return)
        answer("signIn", "signedIn", { ok: true, domains: [{ name: "example.com", account: "Example Studio", active: true }] })
        runs(plan)
        check(pages.tokenField.text === "", "the token left its field")
    }
    readonly property var updatePlan: ({ ok: true, state: "update", address: "ada@example.com", account: "Example Studio", now: 2, then: 3 })
    readonly property var removalPlan: ({
        ok: true, state: "removal", address: "ada@example.com", domain: "example.com", account: "Example Studio", resumes: false,
        goes: [{ part: "rule" }, { part: "worker", name: "a-name" }, { part: "bucket", name: "a-name", mail: { messages: 120, bytes: 4096, whole: true } }, { part: "calendar", events: 12 }, { part: "sending" }],
        records: [], dmarc_choice: null, stays: [], later_mail: "bounces", blockers: [], here: true, unsent: 0
    })
    function body() { return flow.sceneBody.text }
    // The removal runs, from its plan, up to the start of `step`.
    function removeTo(step) {
        pages.removal.addressField.input.forceActiveFocus()
        type("ada@example.com")
        click(pages.primaryButton)
        runs("remove")
        pages.setup.stepStarted(step)
    }

    StepDriver {
        id: driver
        windows: [main]
        timeout: 4000
        steps: [
            { what: "the inbox", until: () => main.visible && test.account !== null,
              then: () => {
                  Theme.motionScale = 0
                  main.showSettings(Qt.TabFocusReason)
              } },
            { what: "Settings", until: () => test.settings !== null && test.settings.visible, then: () => test.sections.openSection("Accounts") },
            { what: "the accounts", until: () => test.sections.accountList.visible && !test.sections.stack.busy,
              then: () => test.sections.openAccount(JSON.parse(MailService.accountsJson).find(a => !a.mailbox).id) },
            { what: "an account of another provider has no mailbox on Cloudflare", until: () => test.onPage(),
              then: () => {
                  check(!test.page.mailboxGroup.visible, "no group")
                  test.sections.openAccount(test.account.id)
              } },
            { what: "the update is there", until: () => test.onPage() && test.page.mailboxGroup.visible && test.page.mailboxUpdateButton.visible,
              then: () => {
                  check(test.page.versionRow.title === "Update available" && !test.page.mailboxLookButton.visible, "got " + test.page.versionRow.title)
                  check(test.page.deleteRow.description.includes("on this computer"), "the copy here goes too, got " + test.page.deleteRow.description)
                  test.click(test.page.mailboxUpdateButton)
              } },
            // ---- The update ----
            { what: "the token for the update", until: () => test.shows("token") && test.pages.tokenField.input.activeFocus,
              then: () => {
                  check(test.flow.sceneTitle.text === "Update your mailbox", "got " + test.flow.sceneTitle.text)
                  test.giveToken("planUpdate")
                  test.click(test.pages.backButton)
              } },
            { what: "Cancel keeps the token that Cloudflare took", until: () => test.shows("token") && test.pages.primaryButton.text === "Check again",
              then: () => {
                  check(test.pages.primaryButton.enabled && test.pages.tokenField.hint.startsWith("Hyperbox still has the token."), "got " + test.pages.tokenField.hint)
                  test.click(test.pages.primaryButton)
                  test.answer("planUpdate", "updatePlanned", test.updatePlan)
              } },
            { what: "what changes", until: () => test.shows("update") && test.pages.primaryButton.activeFocus,
              then: () => {
                  const facts = test.pages.updateCard.facts
                  check(facts[1].value === "Version 3" && facts[2].label === "New" && facts[2].value.startsWith("A calendar"), "got " + JSON.stringify(facts))
                  test.click(test.pages.primaryButton)
                  test.runs("update")
                  check(test.pages.backButton.text === "Stop", "before the upload it can stop, got " + test.pages.backButton.text)
              } },
            { what: "the update runs", until: () => test.runsOn("updating"),
              then: () => {
                  test.pages.setup.stepStarted("answer")
                  check(test.pages.backButton.text === "Close" && test.body().includes("Hyperbox goes on"), "from then on it goes on, got " + test.body())
                  test.answer("update", "updated", { ok: true, state: "went_back", version: 1 })
              } },
            { what: "the version before is in use again", until: () => test.shows("updating") && test.pages.primaryButton.text === "Try again",
              then: () => {
                  check(test.flow.sceneTitle.text === "The new version did not work", "got " + test.flow.sceneTitle.text)
                  test.click(test.pages.primaryButton)
                  test.answer("planUpdate", "updatePlanned", { ok: false, kind: "refused" })
              } },
            { what: "the token is not good any more", until: () => test.shows("updating") && test.pages.primaryButton.text === "Use another token",
              then: () => test.click(test.pages.primaryButton) },
            { what: "a new token: nothing of the first try is left", until: () => test.shows("token"),
              then: () => {
                  check(test.pages.primaryButton.text === "Continue" && test.pages.backButton.text === "Back", "got " + test.pages.primaryButton.text + ", " + test.pages.backButton.text)
                  test.pages.tokenField.input.forceActiveFocus()
                  test.giveToken("planUpdate")
                  test.answer("planUpdate", "updatePlanned", Object.assign({}, test.updatePlan, { now: null }))
              } },
            { what: "a mailbox that does not work", until: () => test.shows("update"),
              then: () => {
                  check(test.flow.sceneTitle.text === "Finish the update" && test.pages.updateCard.facts[0].value === "does not work", "got " + test.flow.sceneTitle.text)
                  check(test.pages.updateCard.facts.length === 3, "nobody knows what is new, got " + JSON.stringify(test.pages.updateCard.facts))
                  test.click(test.pages.primaryButton)
                  test.answer("update", "updated", { ok: true, state: "done", version: 2 })
              } },
            { what: "up to date", until: () => test.shows("updating") && test.pages.primaryButton.text === "Done",
              then: () => {
                  check(!test.pages.backButton.visible, "one way on")
                  test.click(test.pages.primaryButton)
              } },
            // ---- The version on the account's page ----
            { what: "the account's page, with the focus where it was", until: () => test.onPage() && test.page.mailboxUpdateButton.activeFocus,
              then: () => {
                  const row = test.page.versionRow
                  const says = (version, title, text, update, look) => {
                      test.page.mailboxVersion = version
                      check(row.title === title && row.description.includes(text), title + ": got " + row.title + ", " + row.description)
                      check(test.page.mailboxUpdateButton.visible === update && test.page.mailboxLookButton.visible === look, "the buttons of: " + row.description)
                  }
                  says({ version: 2, works: true, asking: false, update: false }, "Version", "Up to date, with version 2.", false, false)
                  // After an update that was interrupted, this is the only way to repair it.
                  says({ version: 2, works: false, asking: false, update: false }, "The mailbox does not work", "An update can repair it.", true, false)
                  says({ version: null, works: true, asking: false, update: false }, "Version", "select Update to go on", true, true)
                  says({ version: null, works: true, asking: true, update: false }, "Version", "asks the mailbox", false, false)
                  says({ version: 1, works: true, asking: false, update: true }, "Update available", `Version ${MailboxUpdates.version} is ready.`, true, false)
                  test.click(test.page.mailboxDeleteButton)
              } },
            // ---- The removal ----
            { what: "the token for the removal", until: () => test.shows("token") && test.pages.tokenField.input.activeFocus,
              then: () => {
                  test.giveToken("planRemoval")
                  test.answer("planRemoval", "removalPlanned", test.removalPlan)
              } },
            { what: "what goes", until: () => test.shows("removal"),
              then: () => {
                  check(test.pages.partsList.steps[0].label === "All its mail" && test.pages.partsList.steps[0].meta === "120 messages", "the mail first, got " + test.pages.partsList.steps[0].meta)
                  check(test.pages.partsList.steps[1].label === "Its calendar" && test.pages.partsList.steps[1].meta === "12 events", "then the calendar, got " + test.pages.partsList.steps[1].meta)
                  const here = test.pages.removal.hereBanner
                  check(here.visible && here.text.includes("go from this computer too") && here.text.includes("On other computers"), "each computer before the yes, got " + here.text)
                  test.key(Qt.Key_Return)
                  check(test.pages.removal.addressField.input.activeFocus, "Enter goes to the address")
                  test.type("ada@example.co")
                  test.key(Qt.Key_Return)
                  check(test.pages.page === "removal" && !test.pages.primaryButton.enabled, "another address is no yes")
                  test.type("m")
                  test.key(Qt.Key_Return)
                  check(test.pages.page === "removal" && test.pages.primaryButton.activeFocus, "Enter goes to the red button first")
                  test.key(Qt.Key_Return)
                  test.runs("remove")
                  test.pages.setup.stepStarted("check")
              } },
            { what: "the removal runs", until: () => test.runsOn("removing"),
              then: () => {
                  check(test.body().includes("Hyperbox stops"), "before the first change the page must stay, got " + test.body())
                  test.pages.setup.stepStarted("rule")
                  check(test.body().includes("Hyperbox goes on"), "got " + test.body())
                  test.click(test.pages.backButton)
              } },
            { what: "stopped, with the rule still there", until: () => test.shows("removing") && test.pages.primaryButton.text === "Continue",
              then: () => {
                  check(test.body().startsWith("You cannot keep this mailbox any more.\n"), "got " + test.body())
                  test.click(test.pages.primaryButton)
                  test.answer("planRemoval", "removalPlanned", Object.assign({}, test.removalPlan, { resumes: true }))
              } },
            { what: "the plan again: it needs a new yes", until: () => test.shows("removal"),
              then: () => {
                  check(test.pages.removal.typed === "" && !test.pages.primaryButton.enabled, "the field is empty")
                  test.removeTo("deliveries")
                  test.answer("remove", "removed", { ok: false, kind: "offline", step: "deliveries" })
              } },
            { what: "stopped after the rule went", until: () => test.shows("removing") && test.pages.problemBanner.visible,
              then: () => {
                  check(test.body().includes("it gets no new mail"), "got " + test.body())
                  test.click(test.pages.primaryButton)
                  const left = test.removalPlan.goes.slice(1)
                  test.answer("planRemoval", "removalPlanned", Object.assign({}, test.removalPlan, { resumes: true, goes: left }))
              } },
            { what: "the rest", until: () => test.shows("removal"),
              then: () => {
                  test.removeTo("check")
                  test.answer("remove", "removed", { ok: false, kind: "offline", step: "check" })
              } },
            { what: "stopped in its first step", until: () => test.shows("removing"),
              then: () => {
                  check(test.body().includes("You cannot keep"), "an earlier removal deleted something, got " + test.body())
                  test.click(test.pages.primaryButton)
                  test.answer("planRemoval", "removalPlanned", Object.assign({}, test.removalPlan, { resumes: true }))
              } },
            { what: "the last plan", until: () => test.shows("removal"),
              then: () => {
                  test.removeTo("mail")
                  test.pages.setup.mailLeft(90)
              } },
            { what: "the mail goes", until: () => test.runsOn("removing"),
              then: () => {
                  check(test.pages.setUpSteps.steps.find(s => s.label === "Delete the mail").meta === "90 left", "how much is left")
                  test.answer("remove", "removed", { ok: false, kind: "account" })
              } },
            { what: "the mailbox is gone, the account is not", until: () => test.shows("removing") && test.pages.primaryButton.text === "Remove account",
              then: () => test.click(test.pages.primaryButton) },
            { what: "the question of the account does not promise a mailbox", until: () => test.settings.removeDialog.visible,
              then: () => {
                  const body = test.settings.removeDialog.body
                  check(body.includes("Cloudflare has no mailbox") && !body.includes("stay on Cloudflare"), "got " + body)
                  test.key(Qt.Key_Escape)
              } },
            { what: "the first way says that the mailbox stays", until: () => test.onPage() && !test.settings.removeDialog.visible,
              then: () => test.click(test.page.removeButton) },
            { what: "its question", until: () => test.settings.removeDialog.visible,
              then: () => {
                  check(test.settings.removeDialog.body.includes("stay on Cloudflare"), "got " + test.settings.removeDialog.body)
                  test.key(Qt.Key_Escape)
              } },
            { what: "a removal that did not end shows on the page", until: () => test.onPage() && !test.settings.removeDialog.visible,
              then: () => {
                  test.page.account = Object.assign({}, test.account, { mailboxEnding: true })
                  check(!test.page.versionRow.visible && test.page.deleteRow.title === "The mailbox is being deleted", "got " + test.page.deleteRow.title)
                  check(test.page.mailboxDeleteButton.text === "Finish the removal", "got " + test.page.mailboxDeleteButton.text)
                  check(test.page.removeRow.description === "What is left of the mailbox stays on Cloudflare.", "no promise of a mailbox, got " + test.page.removeRow.description)
                  test.sections.askRemove(test.page.account)
              } },
            { what: "its question does not promise a mailbox either", until: () => test.settings.removeDialog.visible,
              then: () => {
                  check(test.settings.removeDialog.body.includes("being deleted"), "got " + test.settings.removeDialog.body)
                  test.key(Qt.Key_Escape)
              } }
        ]
    }
}
