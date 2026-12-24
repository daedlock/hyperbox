import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. "Your domain on Cloudflare" from the chooser to the inbox, on the
// real AddAccount and CloudflareSetup in the demo service: no network, the test sends the answers.
// Real clicks and keys on each control: the token with the page on Cloudflare, the name and the
// domain (one of 100), what blocks a set-up, the plan with its records, the set-up with its steps,
// the save, the first sync. The token leaves its field when it was used and when the person goes
// back. tst_SetupCloudflareStops has the errors, the stops and the mailbox that exists.
Item {
    id: test
    readonly property bool busy: driver.busy
    property var urls: []
    property string addedName: ""
    // Where the steps are while the set-up runs.
    property real stepsAt: 0
    readonly property CloudflareSteps pages: flow.cloudflare

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function click(item) {
        check(item && item.visible && item.enabled, "clickable: " + (item ? item.text || item.label : "null"))
        // A press of its own, not the second one of a double click.
        pages.pressed.stop()
        // A long page scrolls.
        flow.ensureVisible(item)
        if (item) events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function type(text) {
        for (const c of text) events.keyClickChar(c, Qt.NoModifier, -1)
    }
    function key(k) {
        pages.pressed.stop()
        events.keyClick(k, Qt.NoModifier, -1)
    }
    // The page made this call, and it goes on running: the demo's own answer, which can come while a
    // click still runs, is taken back.
    property string lastCall: ""
    function runs(call) {
        pages.setup.stop()
        check(lastCall === call, "the page calls " + call + ", got " + lastCall)
        if (pages.running === call) return
        pages.start(call, pages.page === "setUp" && call === "plan")
        if (call === "setUp") pages.halted = false
    }
    Connections {
        target: pages
        function onRunningChanged() { if (pages.running !== "") test.lastCall = pages.running }
    }
    // The answer of the call that runs.
    function answer(call, json) {
        runs(call)
        const signal = { signIn: "signedIn", plan: "planned", save: "saved" }[call] ?? "opened"
        pages.setup[signal](JSON.stringify(json))
    }
    readonly property bool settled: flow.settled && !flow.cloudflare.working
    function shows(view) { return test.settled && flow.view === "cloudflare/" + view }

    readonly property var plan: ({
        ok: true, state: "set_up", address: "ada@domain-042.example", domain: "domain-042.example", account: "Example Studio", resumes: false,
        parts: [{ part: "workers_dev", exists: true, name: "example-studio" }, { part: "worker", exists: false, name: "hyperbox-mail-0123456789ab" },
            { part: "bucket", exists: false, name: "hyperbox-mail-0123456789ab" }, { part: "sending", exists: false }, { part: "routing", exists: false },
            { part: "rule", exists: false }, { part: "discovery", exists: false }],
        records: [{ kind: "MX", name: "domain-042.example", content: "route1.mx.cloudflare.net", priority: 12 },
            { kind: "TXT", name: "_dmarc.domain-042.example", content: "v=DMARC1; p=reject;", priority: null }],
        blockers: [], warnings: [{ warning: "strict_policy" }]
    })
    readonly property var settingsPermission: ({ permission: "zone_settings", scope: "Zone", group: "Zone Settings", access: "Edit" })
    function blocked(blockers) { return Object.assign({}, plan, { blockers: blockers }) }

    TestEvent { id: events }
    AddAccount {
        id: flow
        anchors.fill: parent
        openUrl: url => test.urls = test.urls.concat([url])
        onAdded: name => test.addedName = name
    }

    StepDriver {
        id: driver
        timeout: 4000
        steps: [
            { what: "the chooser: the last way in", until: () => flow.settled && flow.step === "welcome" && flow.googleButton.activeFocus,
              then: () => {
                  Theme.motionScale = 0
                  flow.syncWaitMax = 1500
                  check(flow.cloudflareButton.text === "Your domain on Cloudflare" && flow.cloudflareButton.icon.name === "globe"
                        && flow.cloudflareButton.variant === "ghost" && flow.cloudflareButton.width === flow.otherButton.width, "the same form as Other provider")
                  check(flow.cloudflareButton.y > flow.otherButton.y, "under Other provider")
                  flow.cloudflareButton.forceActiveFocus(Qt.TabFocusReason)
                  key(Qt.Key_Space)
              } },
            { what: "the token", until: () => shows("token") && pages.tokenField.input.activeFocus,
              then: () => {
                  check(flow.sceneTitle.text === "Connect Cloudflare", "the title, got " + flow.sceneTitle.text)
                  check(pages.tokenField.echoMode === TextInput.Password, "the token is hidden")
                  check(pages.tokenCard.steps.length === 3 && !JSON.stringify(pages.tokenCard.steps).includes("policy"), "nothing to add by hand, got " + JSON.stringify(pages.tokenCard.steps))
                  check(!pages.primaryButton.enabled, "Continue waits for the token")
                  key(Qt.Key_Return)
                  check(!pages.working, "Enter does nothing without a token")
                  click(pages.tokenCard.headButton)
                  check(test.urls.length === 1 && test.urls[0] === pages.setup.tokenPage() && test.urls[0].startsWith("https://dash.cloudflare.com/"), "Cloudflare's token page, got " + test.urls)
                  pages.tokenField.input.forceActiveFocus()
                  type("example-token")
                  key(Qt.Key_Escape)
              } },
            { what: "Esc: the chooser, and the token is gone", until: () => flow.settled && flow.step === "welcome",
              then: () => {
                  check(pages.token === "" && pages.tokenField.text === "", "no token stays, got " + pages.tokenField.text)
                  click(flow.cloudflareButton)
              } },
            { what: "the token again", until: () => shows("token") && pages.tokenField.input.activeFocus,
              then: () => {
                  type("example-token")
                  key(Qt.Key_Return)
                  test.runs("signIn")
                  check(pages.primaryButton.loading && pages.tokenField.readOnly, "the sign-in runs")
                  check(pages.backButton.text === "Cancel", "Cancel")
                  test.answer("signIn", { ok: true, domains: Array.from({ length: 100 }, (_, i) =>
                      ({ name: "domain-" + String(i + 1).padStart(3, "0") + ".example", account: "Example Studio", active: i < 99 })) })
              } },
            { what: "the address", until: () => shows("address") && pages.nameField.input.activeFocus,
              then: () => {
                  check(flow.sceneTitle.text === "Choose your address", "the title, got " + flow.sceneTitle.text)
                  check(pages.token === "" && pages.tokenField.text === "", "the token left its field")
                  check(pages.domainField.options.length === 100 && pages.domain === "domain-001.example", "100 domains, the first one chosen")
                  check(pages.domainField.options[99].hint === "not active", "a domain that is not active says so")
                  check(!pages.primaryButton.enabled, "Continue waits for the name")
                  type("ada")
                  click(pages.domainField.trigger)
              } },
            { what: "the list of domains", until: () => pages.domainField.list?.opened,
              then: () => {
                  check(pages.domainField.list.height <= 320, "100 domains scroll, got " + pages.domainField.list.height)
                  type("domain-042")
                  key(Qt.Key_Return)
              } },
            { what: "a domain by its letters", until: () => !pages.domainField.open && pages.domain === "domain-042.example",
              then: () => {
                  check(pages.nameField.hint === "ada@domain-042.example", "the whole address, got " + pages.nameField.hint)
                  click(pages.primaryButton)
                  test.runs("plan")
                  check(pages.nameField.readOnly && !pages.domainField.enabled, "the check runs")
                  check(flow.sceneBody.text === "Hyperbox looks at the domain on Cloudflare…", "the page says so, got " + flow.sceneBody.text)
                  test.answer("plan", test.blocked([
                      { blocker: "permission", permission: test.settingsPermission, page: "https://dash.cloudflare.com/token" },
                      { blocker: "r2_off", page: "https://dash.cloudflare.com/r2" }]))
              } },
            { what: "what the person changes first", until: () => shows("blocked") && pages.primaryButton.activeFocus,
              then: () => {
                  check(pages.primaryButton.text === "Check again", "Check again, got " + pages.primaryButton.text)
                  check(!pages.partsList.visible && !pages.recordsCard.visible, "no plan to say yes to")
                  const [token, r2] = [pages.blockerCards.itemAt(0), pages.blockerCards.itemAt(1)]
                  check(token.title === "The token needs one more permission" && token.facts[0].value.replace(/\u00a0/g, " ") === "Zone Settings (write)", "the permission by its name")
                  check(r2.title === "R2 is off", "R2, got " + r2.title)
                  test.urls = []
                  click(token.actionButton(0))
                  click(r2.actionButton(0))
                  check(test.urls.join() === "https://dash.cloudflare.com/token,https://dash.cloudflare.com/r2", "each its page, got " + test.urls)
                  click(token.actionButton(1))
              } },
            { what: "Use another token: the token, with what it needs", until: () => shows("token") && pages.tokenField.input.activeFocus,
              then: () => {
                  type("another-token")
                  click(pages.primaryButton)
                  test.answer("signIn", { ok: true, domains: [{ name: "domain-001.example", account: "Example Studio", active: true },
                      { name: "domain-042.example", account: "Example Studio", active: true }] })
              } },
            { what: "the address as it was", until: () => shows("address") && pages.nameField.input.activeFocus,
              then: () => {
                  check(pages.address === "ada@domain-042.example", "the name and the domain stay, got " + pages.address)
                  key(Qt.Key_Return)
                  test.answer("plan", test.blocked([{ blocker: "r2_off", page: "https://dash.cloudflare.com/r2" }]))
              } },
            { what: "one blocker is left", until: () => shows("blocked") && pages.primaryButton.activeFocus,
              then: () => {
                  check(pages.blockerCards.count === 1, "one card, got " + pages.blockerCards.count)
                  key(Qt.Key_Return)
                  test.answer("plan", test.plan)
              } },
            { what: "the plan", until: () => shows("plan"),
              then: () => {
                  check(flow.sceneTitle.text === "Check what Hyperbox adds" && flow.sceneBody.text === "ada@domain-042.example", "the words, got " + flow.sceneBody.text)
                  check(pages.partsList.steps.length === 6 && !pages.partsList.steps.some(s => s.label === "A name for your account"), "only the new parts")
                  check(pages.partsList.steps[0].label === "The mailbox" && pages.partsList.steps[0].detail === "It has a calendar too.", "the calendar, got " + pages.partsList.steps[0].detail)
                  check(pages.recordsCard.title === "2 new DNS records", "the count, got " + pages.recordsCard.title)
                  check(!pages.recordRows.itemAt(0).visible, "the list is closed")
                  check(pages.warningsList.visible && pages.warningsList.steps[0].label === "Only Cloudflare can send for this domain", "the warning")
                  click(pages.recordsCard.headButton)
              } },
            { what: "the records", until: () => pages.recordRows.itemAt(0).visible,
              then: () => {
                  check(pages.recordRows.itemAt(0).value === "12 route1.mx.cloudflare.net" && pages.recordRows.itemAt(1).value === "v=DMARC1; p=reject;", "each value with its priority")
                  check(pages.recordsCard.headButton.text === "Hide", "Hide")
                  pages.recordsCard.headButton.forceActiveFocus(Qt.TabFocusReason)
                  key(Qt.Key_Return)
              } },
            { what: "Enter on Hide closes them", until: () => !pages.recordRows.itemAt(0).visible,
              then: () => {
                  check(pages.page === "plan" && !pages.working, "nothing started")
                  flow.forceActiveFocus()
                  key(Qt.Key_Return)
                  check(pages.page === "plan" && !pages.working && pages.primaryButton.activeFocus, "the first Enter only goes to the button")
                  click(pages.backButton)
              } },
            { what: "Back: the address", until: () => shows("address"),
              then: () => {
                  click(pages.primaryButton)
                  test.answer("plan", test.plan)
              } },
            { what: "the plan again", until: () => shows("plan"),
              then: () => {
                  click(pages.primaryButton)
                  test.runs("setUp")
              } },
            { what: "the set-up runs", until: () => flow.settled && flow.view === "cloudflare/setUp",
              then: () => {
                  check(flow.sceneTitle.text === "Setting up your mailbox", "the title, got " + flow.sceneTitle.text)
                  check(pages.backButton.text === "Stop" && pages.backButton.enabled, "Stop")
                  const order = ["check", "storage", "worker", "answer", "sending", "receiving", "rule", "discovery", "test", "finish"]
                  check(pages.setUpSteps.steps.length === order.length, "each step of the set-up")
                  order.forEach((step, at) => {
                      pages.setup.stepStarted(step)
                      const states = pages.setUpSteps.steps.map(s => s.state)
                      check(states.every((s, i) => s === (i < at ? "done" : i > at ? "wait" : "run")), step + ": " + states)
                  })
                  check(!pages.backButton.enabled, "no Stop in the last step")
                  key(Qt.Key_Escape)
                  check(pages.running === "setUp", "and Esc does not stop it")
                  check(!flow.keepOpen, "not held before the mailbox works")
                  test.stepsAt = pages.setUpSteps.mapToItem(flow, 0, 0).y
                  test.answer("setUp", { ok: true })
                  check(pages.running === "save" && flow.keepOpen, "the save runs and holds the page")
                  check(flow.sceneTitle.text === "Your mailbox is ready", "the title, got " + flow.sceneTitle.text)
                  key(Qt.Key_Escape)
                  check(pages.running === "save", "Esc does not leave the save")
                  test.answer("save", { ok: true, id: 9, name: "domain-042.example", tone: 2 })
              } },
            { what: "Connected holds", until: () => flow.connected,
              then: () => {
                  check(pages.primaryButton.text === "Connected" && !pages.primaryButton.loading && pages.backButton.opacity === 0 && !pages.backButton.enabled, "Connected, no Back")
                  check(pages.setUpSteps.steps.every(s => s.state === "done"), "every step is done")
                  const at = pages.setUpSteps.mapToItem(flow, 0, 0).y
                  check(Math.abs(at - test.stepsAt) < 1, "the steps stay in their place: " + test.stepsAt + " to " + at)
              } },
            { what: "the first sync", until: () => flow.settled && flow.view === "syncing",
              then: () => check(!pages.visible && flow.sceneTitle.text === "Getting your mail", "as after each other way in") },
            { what: "done names the address", until: () => flow.settled && flow.view === "done",
              then: () => check(flow.sceneBody.text === "ada@domain-042.example is on this computer.", "got " + flow.sceneBody.text) },
            { what: "added", until: () => test.addedName === "domain-042.example" }
        ]
    }
}
