import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. A new mailbox meets a removal of its address that did not end: the
// person finishes it from the set-up, and the same page then makes a new mailbox. Also the words of
// each kind of an update and a removal. The demo service: the test sends the answers.
Item {
    id: test
    readonly property bool busy: driver.busy
    readonly property CloudflareSteps pages: flow.cloudflare

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function click(item) {
        check(item && item.visible && item.enabled, "clickable: " + (item ? item.text || item.label : "null"))
        pages.pressed.stop()
        flow.ensureVisible(item)
        events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function type(text) {
        for (const c of text) events.keyClickChar(c, Qt.NoModifier, -1)
    }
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
    function shows(view) { return flow.settled && flow.view === "cloudflare/" + view && !pages.working }
    function signIn() {
        type("example-token")
        click(pages.primaryButton)
        answer("signIn", "signedIn", { ok: true, domains: [{ name: "example.com", account: "Example Studio", active: true }] })
    }
    readonly property var plan: ({
        ok: true, state: "removal", address: "ada@example.com", domain: "example.com", account: "Example Studio", resumes: true,
        goes: [{ part: "worker", name: "a-name" }], records: [], stays: [{ part: "sending", why: "not_added" }],
        dmarc_choice: { kind: "TXT", name: "_dmarc.example.com", content: "v=DMARC1; p=reject;", priority: null },
        later_mail: "bounces", blockers: [], here: false, unsent: 0
    })

    // Each kind has words, with no hole in them.
    function checkWords() {
        const whole = (kind, texts) => check(texts.every(t => t !== "" && !/undefined|null|%\d/.test(t)), kind + " has its words, got " + texts)
        const goes = [{ part: "rule" }, { part: "worker" }, { part: "bucket", mail: { messages: 5000, bytes: 9, whole: false } }, { part: "calendar", events: 1234 }, { part: "discovery", then: "you@example.com" }, { part: "sending" }, { part: "routing" }, { part: "dmarc" }]
        for (const line of goes.map(words.goes)) whole(line.label, [line.label, line.meta, line.detail ?? "-"])
        for (const [count, text] of [[0, "no event"], [1, "1 event"], [2, "2 events"]]) check(words.goes({ part: "calendar", events: count }).meta === text, "got " + words.goes({ part: "calendar", events: count }).meta)
        for (const part of ["sending", "routing", "dmarc", "discovery"])
            for (const why of [{ why: "other_mailboxes", addresses: ["you@example.com"] }, { why: "other_rules", addresses: ["*@example.com"] }, { why: "other_senders", workers: ["shop"] }, { why: "not_added" }, { why: "changed" }, { why: "leads_elsewhere" }]) {
                const line = words.stays(Object.assign({ part: part }, why))
                whole(part + " " + why.why, [line.label, line.detail])
            }
        check(words.stays({ part: "sending", why: "other_senders", workers: ["shop", "news"] }).detail.includes("shop, news"), "the Workers by name")
        for (const kind of ["bounces", "other_rule", "dropped", "other_provider"]) whole(kind, [words.laterMail(kind).text])
        const cards = words.blockers({ domain: "example.com", address: "ada@example.com", blockers: [{ blocker: "worker_in_use", by: ["info@example.net"] }, { blocker: "bucket_in_use", by: ["backup"] }, { blocker: "other_files", bucket: "a-name" }, { blocker: "removing" }].map(b => Object.assign({ page: "https://dash.cloudflare.com/" }, b)) })
        for (const card of cards) whole(card.title, [card.title, card.text, card.page])
        for (const state of ["up_to_date", "no_mailbox", "other_mailbox", "not_ours", "unfinished", "removing", "not_answering", "two_versions"])
            for (const purpose of ["update", "remove"]) {
                const says = words.answer({ state: state, address: "ada@example.com", version: 2, page: null }, purpose)
                whole(state, [says.title, says.head, says.text])
            }
        for (const during of ["planUpdate", "update", "planRemoval", "remove"])
            for (const kind of ["offline", "busy", "refused", "changed", "not_ready", "keyring", "account", "failed"])
                whole(during + " " + kind, [words.problem({ kind: kind }, during, "ada@example.com", "the keyring").text])
    }

    TestEvent { id: events }
    CloudflareWords { id: words }
    AddAccount {
        id: flow
        width: parent.width
        height: 800
        firstRun: false
    }

    StepDriver {
        id: driver
        timeout: 4000
        steps: [
            { what: "the chooser", until: () => flow.settled && flow.step === "welcome",
              then: () => {
                  Theme.motionScale = 0
                  test.checkWords()
                  click(flow.cloudflareButton)
              } },
            { what: "the token", until: () => shows("token") && pages.tokenField.input.activeFocus, then: () => test.signIn() },
            { what: "the address", until: () => shows("address") && pages.nameField.input.activeFocus,
              then: () => {
                  type("ada")
                  click(pages.primaryButton)
                  test.answer("plan", "planned", { ok: true, state: "set_up", address: "ada@example.com", domain: "example.com", account: "Example Studio", resumes: false,
                      parts: [], records: [], warnings: [], blockers: [{ blocker: "removing", page: "https://dash.cloudflare.com/" }] })
              } },
            { what: "a removal is in the way", until: () => shows("blocked"),
              then: () => {
                  click(pages.blockerCards.itemAt(0).actionButton(0))
                  test.answer("planRemoval", "removalPlanned", test.plan)
              } },
            { what: "what is left of it", until: () => shows("removal"),
              then: () => {
                  check(pages.partsList.steps[0].detail.includes("its calendar if it has one"), "nobody knows its events, got " + pages.partsList.steps[0].detail)
                  check(pages.removal.staysList.steps[0].detail === "Hyperbox did not add it.", "why it stays")
                  check(!pages.removal.hereBanner.text.includes("this computer"), "no account here, got " + pages.removal.hereBanner.text)
                  check(!pages.removal.dmarcToo, "the record stays until the person says so")
                  click(pages.removal.dmarcSwitch)
                  check(pages.removal.dmarcToo, "the switch is on")
                  pages.removal.addressField.input.forceActiveFocus()
                  type("ada@example.com")
                  click(pages.primaryButton)
                  test.answer("remove", "removed", { ok: true, account: false })
              } },
            { what: "the address is free", until: () => shows("removing") && pages.primaryButton.text === "Done",
              then: () => click(pages.primaryButton) },
            { what: "the chooser again", until: () => flow.settled && flow.step === "welcome", then: () => click(flow.cloudflareButton) },
            { what: "a new mailbox starts from its first page", until: () => shows("token"),
              then: () => {
                  check(pages.primaryButton.text === "Continue" && pages.backButton.visible, "got " + pages.primaryButton.text + ", back " + pages.backButton.visible)
                  pages.tokenField.input.forceActiveFocus()
                  test.signIn()
              } },
            { what: "and goes on", until: () => shows("address"), then: () => {} }
        ]
    }
}
