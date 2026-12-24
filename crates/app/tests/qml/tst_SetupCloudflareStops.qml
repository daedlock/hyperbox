import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. The ways in "Your domain on Cloudflare" that do not go straight
// (tst_SetupCloudflare has that one): each error of the token, the address and the plan in its
// place, a set-up that the person stops or that stops by itself for each reason, a save that fails,
// and the mailbox that exists, with its password or a new one. The demo service: the test sends the
// answers. Also the words of each kind of CloudflareSetup's module doc.
Item {
    id: test
    readonly property bool busy: driver.busy
    property int closedCount: 0
    property string addedName: ""
    // Where "Show" is before it opens the records.
    property real showAt: 0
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
    function secondClick(item) { events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1) }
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

    readonly property var sending: ({ permission: "sending", scope: "Account", group: "Email Sending", access: "Edit" })
    readonly property var rules: ({ permission: "routing_rules", scope: "Zone", group: "Email Routing Rules", access: "Edit" })
    readonly property var plan: ({
        ok: true, state: "set_up", address: "ada@example.com", domain: "example.com", account: "Example Studio", resumes: false,
        parts: [{ part: "worker", exists: false, name: "hyperbox-mail-0123456789ab" }], records: [], blockers: [], warnings: []
    })
    function signIn(answer) {
        pages.tokenField.input.forceActiveFocus()
        pages.tokenField.input.selectAll()
        type("example-token")
        key(Qt.Key_Return)
        test.answer("signIn", answer)
    }
    readonly property var domains: ({ ok: true, domains: [{ name: "example.com", account: "Example Studio", active: true }, { name: "old.example", account: "Example Studio", active: false }] })
    // The plan again, from a set-up that stopped, up to the step `step` of the new one.
    function planAgain() {
        click(pages.primaryButton)
        test.answer("plan", Object.assign({}, test.plan, { resumes: true }))
    }
    function setUpTo(step) {
        click(pages.primaryButton)
        runs("setUp")
        pages.setup.stepStarted(step)
    }
    function marked(step, state) {
        const labels = { test: "Send a test message", sending: "Turn on sending" }
        return pages.setUpSteps.steps.find(s => s.label === labels[step]).state === state
    }

    TestEvent { id: events }
    CloudflareWords { id: words }
    AddAccount {
        id: flow
        width: parent.width
        height: 800
        firstRun: false
        onClosed: test.closedCount += 1
        onAdded: name => test.addedName = name
    }

    Loader {
        id: second
        active: false
        sourceComponent: AddAccount { step: "cloudflare" }
    }
    // The whole item shows in the window of the page.
    function inWindow(item) {
        const at = item.mapToItem(flow, 0, 0).y
        return at > 0 && at + item.height <= flow.height
    }

    // Each kind has words, with no hole in them.
    function checkWords() {
        const whole = (kind, texts) => check(texts.every(t => t !== "" && !/undefined|null|%\d/.test(t)), kind + " has its words, got " + texts)
        for (const part of ["workers_dev", "bucket", "worker", "sending", "routing", "rule", "discovery"]) {
            const line = words.part({ part: part, exists: false, name: "a-name" })
            whole(part, [line.label, line.meta])
        }
        const warnings = [{ warning: "other_senders", signs: ["TXT example.com"] }, { warning: "in_use" }, { warning: "strict_policy" }, { warning: "parent_policy", domain: "example.com" },
            { warning: "mail_at_address", hosts: ["192.0.2.1"] }, { warning: "old_rules", addresses: ["*@example.com"] }, { warning: "catch_all" }]
        for (const warning of warnings) {
            const line = words.warning(warning)
            whole(warning.warning, [line.label, line.detail])
            check(line.state === "warn", "a warning shows its mark")
        }
        const blockers = [{ blocker: "domain_not_active" }, { blocker: "permission", permission: test.sending }, { blocker: "permission", permission: test.rules }, { blocker: "name_taken", what: "worker", name: "a-name" },
            { blocker: "name_taken", what: "bucket", name: "a-name" }, { blocker: "name_taken", what: "rule", name: "a-name" }, { blocker: "r2_off" }, { blocker: "verified_only" }, { blocker: "other_provider", hosts: ["mx.example.net"] },
            { blocker: "mta_sts", readable: true }, { blocker: "mta_sts", readable: false }, { blocker: "root_spf", records: ["v=spf1 -all"] }, { blocker: "address_in_use" }, { blocker: "sending_records", codes: ["2008"] }, { blocker: "removing" }]
        const cards = words.blockers({ domain: "example.com", address: "ada@example.com", blockers: blockers.map(b => Object.assign({ page: "https://dash.cloudflare.com/" }, b)) })
        check(cards.length === blockers.length - 1 && cards[0].facts.length === 2, "one card for the two permissions, one for each other blocker")
        for (const card of cards) whole(card.title, [card.title, card.text, card.page])
        // What a person can lose, or must wait for, is said before they change it.
        const says = (title, text) => check(cards.some(c => c.title === title && c.text.includes(text)), title + ": " + text)
        says("An R2 bucket has the name of this mailbox", "that mail is gone")
        says("An R2 bucket has the name of this mailbox", "remove a-name")
        says("A Worker has the name of this mailbox", "its folders and read marks are gone")
        says("The MTA-STS policy stops Cloudflare", "max_age")
        for (const during of ["signIn", "plan", "setUp", "open", "newPassword", "save", "saveSignedIn"])
            for (const kind of ["offline", "busy", "refused", "permission", "changed", "not_ready", "keyring", "duplicate", "failed"])
                whole(during + " " + kind, [words.problem({ kind: kind, permissions: [test.sending] }, during, "ada@example.com", "the keyring").text])
        check(words.problem({ kind: "busy", retry_after: 200 }, "plan", "", "").text.includes("4 minutes"), "the wait that Cloudflare asked for")
        // A long address can go on in a second line; a short one has nothing added.
        check(words.breakable("ada@example.com") === "ada@example.com", "a short address stays as it is")
        const long = "a".repeat(64) + "@example.com"
        check(words.breakable(long).split("\u200b").every(p => p.length <= 31) && words.breakable(long).replace(/\u200b/g, "") === long, "a long one can break")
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
            // ---- The token ----
            { what: "the token", until: () => shows("token") && pages.tokenField.input.activeFocus,
              then: () => test.signIn({ ok: false, kind: "not_token" }) },
            { what: "not a token", until: () => shows("token") && pages.tokenField.error !== "" && pages.tokenField.input.activeFocus,
              then: () => {
                  check(pages.tokenField.error === "This is not a Cloudflare token. Copy the whole token again.", "got " + pages.tokenField.error)
                  check(pages.tokenField.input.selectedText !== "" && !pages.problemBanner.visible, "the text is selected, no banner")
                  type("x")
                  check(pages.tokenField.error === "", "typing clears the error")
                  test.signIn({ ok: false, kind: "refused" })
              } },
            { what: "a refused token", until: () => shows("token") && pages.tokenField.error.startsWith("Cloudflare does not accept this token."),
              then: () => {
                  check(!pages.problemBanner.visible, "said once")
                  test.signIn({ ok: false, kind: "no_domains" })
              } },
            { what: "no domain", until: () => shows("token") && pages.tokenField.error.startsWith("This token opens no domain."),
              then: () => test.signIn({ ok: false, kind: "permission", permissions: [test.sending, test.rules] }) },
            { what: "the missing permissions by name", until: () => shows("token") && pages.tokenCard.title === "The token needs 2 more permissions" && pages.tokenField.input.activeFocus,
              then: () => {
                  check(pages.tokenCard.text.replace(/\u00a0/g, " ").startsWith("Missing: Email Sending (write), Email Routing Rules (write)."), "got " + pages.tokenCard.text)
                  check(JSON.stringify(pages.tokenCard.steps[0]).includes("pencil"), "how to add them, got " + JSON.stringify(pages.tokenCard.steps[0]))
                  check(flow.scenePage.contentHeight <= flow.height, "the page fits the default window, got " + flow.scenePage.contentHeight)
                  check(!pages.problemBanner.visible, "said once")
                  test.signIn({ ok: false, kind: "offline" })
              } },
            { what: "offline", until: () => shows("token") && pages.problemBanner.visible && pages.primaryButton.activeFocus,
              then: () => {
                  check(pages.problemBanner.icon === "wifi-off" && pages.primaryButton.text === "Try again", "the banner and Try again")
                  click(pages.primaryButton)
                  test.runs("signIn")
                  click(pages.backButton)
                  check(pages.running === "" && pages.page === "token" && pages.token === "example-token", "Cancel stops it, the token stays to try again")
                  test.signIn(test.domains)
              } },
            // ---- The address ----
            { what: "the address", until: () => shows("address") && pages.nameField.input.activeFocus,
              then: () => {
                  type("ada there")
                  click(pages.primaryButton)
                  test.answer("plan", { ok: false, kind: "address" })
              } },
            { what: "no such address", until: () => shows("address") && pages.nameField.error !== "" && pages.nameField.input.activeFocus,
              then: () => {
                  type("ada")
                  check(pages.nameField.error === "" && pages.name === "ada", "typing goes over the selected name, got " + pages.name)
                  click(pages.primaryButton)
                  test.answer("plan", { ok: false, kind: "duplicate", address: "ada@example.com" })
              } },
            { what: "an account already", until: () => shows("address") && pages.problemBanner.visible,
              then: () => {
                  check(pages.problemBanner.text === "ada@example.com is already in Hyperbox." && pages.primaryButton.text === "Open it", "got " + pages.problemBanner.text)
                  click(pages.primaryButton)
                  check(test.closedCount === 1, "Open it goes to the app")
                  pages.domainField.activated("old.example")
                  check(!pages.problemBanner.visible && pages.primaryButton.text === "Continue", "another domain is another address")
                  check(pages.domainField.hint !== "", "the page says that this one is not active")
                  pages.domainField.activated("example.com")
                  click(pages.primaryButton)
                  test.answer("plan", { ok: false, kind: "no_domain" })
              } },
            { what: "a domain that the token does not open", until: () => shows("address") && pages.domainField.error !== "" && pages.domainField.trigger.activeFocus,
              then: () => {
                  click(pages.primaryButton)
                  test.answer("plan", { ok: false, kind: "refused" })
              } },
            { what: "a token that Cloudflare no longer takes", until: () => shows("address") && pages.primaryButton.text === "Use another token",
              then: () => click(pages.primaryButton) },
            { what: "the token again, with why", until: () => shows("token") && pages.tokenField.error !== "",
              then: () => {
                  check(pages.tokenField.text === "", "the old token is gone")
                  test.signIn(test.domains)
              } },
            { what: "the address once more", until: () => shows("address"),
              then: () => {
                  // A double click on Cancel is one press: the second one would drop the token.
                  click(pages.primaryButton)
                  test.runs("plan")
                  click(pages.backButton)
                  secondClick(pages.backButton)
                  check(pages.running === "" && pages.page === "address", "the check stopped and the page stays, got " + pages.page)
                  click(pages.primaryButton)
                  test.answer("plan", test.plan)
                  // The plan is not on show yet: the click is for a page that the person did not see.
                  check(!flow.settled && pages.view === "plan", "the plan comes")
                  click(pages.primaryButton)
                  check(pages.page === "plan" && !pages.working, "no set-up without a look at the plan")
              } },
            // ---- A set-up that stops ----
            { what: "the yes", until: () => shows("plan"), then: () => test.setUpTo("test") },
            { what: "Stop", until: () => flow.settled && flow.view === "cloudflare/setUp",
              then: () => {
                  click(pages.backButton)
                  check(pages.running === "" && flow.sceneTitle.text === "The set-up stopped", "it stopped, got " + flow.sceneTitle.text)
                  check(test.marked("test", "warn") && !pages.problemBanner.visible, "its step is marked, no error")
                  check(pages.primaryButton.text === "Continue", "Continue, got " + pages.primaryButton.text)
                  // An answer that comes late changes nothing.
                  pages.setup.opened(JSON.stringify({ ok: true }))
                  check(!pages.ready, "a late answer is dropped")
                  test.planAgain()
              } },
            { what: "a plan that goes on from there", until: () => shows("plan"),
              then: () => {
                  check(pages.plan.resumes, "it goes on")
                  test.setUpTo("sending")
                  test.answer("setUp", { ok: false, kind: "changed", step: "sending" })
              } },
            { what: "changed", until: () => shows("setUp") && pages.problemBanner.visible && pages.primaryButton.activeFocus,
              then: () => {
                  check(test.marked("sending", "warn") && pages.primaryButton.text === "Show the new plan", "got " + pages.primaryButton.text)
                  const why = pages.problemBanner.text
                  click(pages.primaryButton)
                  test.runs("plan")
                  check(pages.problemBanner.visible && pages.problemBanner.text === why, "the reason stays while it checks, got " + pages.problemBanner.text)
                  test.answer("plan", Object.assign({}, test.plan, { resumes: true }))
              } },
            { what: "the new plan", until: () => shows("plan"),
              then: () => {
                  // The answer comes in a small window: what happened scrolls into view.
                  flow.height = 480
                  test.setUpTo("test")
              } },
            { what: "the set-up in a small window: its steps and Stop show", until: () => flow.settled && flow.view === "cloudflare/setUp" && flow.scenePage.contentHeight > 480 && test.inWindow(pages.backButton),
              then: () => test.answer("setUp", { ok: false, kind: "not_ready", step: "test" }) },
            { what: "not ready", until: () => shows("setUp") && pages.problemBanner.visible && test.inWindow(pages.primaryButton),
              then: () => {
                  check(pages.primaryButton.text === "Try again", "got " + pages.primaryButton.text)
                  flow.height = 800
                  click(pages.primaryButton)
                  check(pages.problemBanner.visible, "what happened stays until the answer")
                  test.answer("plan", { ok: false, kind: "offline" })
              } },
            { what: "offline on the way to the plan", until: () => shows("setUp") && pages.problemBanner.icon === "wifi-off",
              then: () => {
                  check(test.marked("test", "warn"), "the step stays marked")
                  click(pages.primaryButton)
                  test.answer("plan", { ok: false, kind: "no_domain" })
              } },
            { what: "the domain is gone: its field says so", until: () => shows("address") && pages.domainField.error !== "" && pages.domainField.trigger.activeFocus,
              then: () => {
                  click(pages.primaryButton)
                  test.answer("plan", Object.assign({}, test.plan, { resumes: true, parts: [{ part: "worker", exists: true, name: "a-name" }] }))
              } },
            { what: "a plan with nothing left to make", until: () => shows("plan"),
              then: () => {
                  check(flow.sceneTitle.text === "Finish your mailbox" && !pages.partsList.visible, "got " + flow.sceneTitle.text)
                  click(pages.backButton)
              } },
            { what: "Back", until: () => shows("address"),
              then: () => {
                  click(pages.primaryButton)
                  test.answer("plan", Object.assign({}, test.plan, { records: Array.from({ length: 14 }, (_, i) =>
                      ({ kind: "TXT", name: "example.com", content: "record-" + i, priority: null })) }))
              } },
            { what: "a short plan with many records", until: () => shows("plan"),
              then: () => {
                  test.showAt = pages.recordsCard.headButton.mapToItem(flow, 0, 0).y
                  click(pages.recordsCard.headButton)
              } },
            { what: "the records open under the button, which stays", until: () => pages.recordRows.itemAt(0).visible && flow.scenePage.contentHeight > flow.height,
              then: () => {
                  const at = pages.recordsCard.headButton.mapToItem(flow, 0, 0).y
                  check(Math.abs(at - test.showAt) < 1, "from " + test.showAt + " to " + at)
              } },
            { what: "the plan once more", until: () => shows("plan"),
              then: () => {
                  click(pages.primaryButton)
                  test.answer("setUp", { ok: false, kind: "keyring" })
              } },
            { what: "no keyring: nothing changed", until: () => shows("setUp") && pages.problemBanner.icon === "lock",
              then: () => {
                  check(flow.sceneBody.text === "Nothing changed on Cloudflare.", "got " + flow.sceneBody.text)
                  test.setUpTo("sending")
                  test.answer("setUp", { ok: false, kind: "permission", permissions: [test.sending], step: "sending" })
              } },
            { what: "a permission is missing", until: () => shows("setUp") && pages.primaryButton.text === "Use another token",
              then: () => {
                  check(pages.problemBanner.text.replace(/\u00a0/g, " ").includes("Email Sending (write)"), "its name, got " + pages.problemBanner.text)
                  click(pages.primaryButton)
              } },
            { what: "the token, with its name", until: () => shows("token") && pages.tokenCard.missing !== null,
              then: () => {
                  check(pages.tokenCard.title === "The token needs one more permission", "got " + pages.tokenCard.title)
                  test.signIn(test.domains)
              } },
            { what: "the address is kept", until: () => shows("address"),
              then: () => {
                  check(pages.address === "ada@example.com", "got " + pages.address)
                  click(pages.primaryButton)
                  test.answer("plan", test.plan)
              } },
            // ---- A save that fails ----
            { what: "the plan before a save that fails", until: () => shows("plan"),
              then: () => {
                  test.setUpTo("finish")
                  test.answer("setUp", { ok: true })
                  test.answer("save", { ok: false, kind: "failed" })
              } },
            { what: "not saved", until: () => shows("setUp") && pages.problemBanner.visible,
              then: () => {
                  check(flow.keepOpen && flow.sceneTitle.text === "Your mailbox is ready", "the page holds, got " + flow.sceneTitle.text)
                  click(pages.primaryButton)
                  test.answer("save", { ok: false, kind: "failed" })
                  check(pages.backButton.enabled, "the person can leave")
                  click(pages.backButton)
              } },
            { what: "Back: the token went with the mailbox", until: () => shows("token"),
              then: () => {
                  check(!flow.keepOpen && !pages.problemBanner.visible, "nothing is held")
                  test.signIn(test.domains)
              } },
            // ---- The mailbox exists ----
            { what: "the address of a mailbox that exists", until: () => shows("address"),
              then: () => {
                  click(pages.primaryButton)
                  test.answer("plan", { ok: true, state: "complete", address: "ada@example.com" })
              } },
            { what: "the mailbox exists", until: () => shows("exists") && pages.passwordField.input.activeFocus,
              then: () => {
                  check(flow.sceneTitle.text === "This mailbox is there already" && !pages.primaryButton.enabled, "the password first")
                  check(pages.passwordField.echoMode === TextInput.Password, "the password is hidden")
                  type("not-the-password")
                  key(Qt.Key_Return)
                  test.runs("open")
                  check(!pages.newPasswordButton.enabled, "no other way while it runs")
                  test.answer("open", { ok: false, kind: "password" })
              } },
            { what: "a wrong password", until: () => shows("exists") && pages.passwordField.error !== "" && pages.passwordField.input.activeFocus,
              then: () => {
                  check(pages.passwordField.input.selectedText === "not-the-password", "it is selected")
                  click(pages.newPasswordButton)
              } },
            { what: "a new password asks first", until: () => shows("newPassword") && pages.backButton.activeFocus,
              then: () => {
                  check(flow.sceneTitle.text === "Make a new password?" && pages.password === "", "the question, and no old password")
                  key(Qt.Key_Return)
              } },
            { what: "Enter is not the yes: back", until: () => shows("exists"),
              then: () => {
                  check(pages.passwordField.text === "", "an empty field")
                  click(pages.newPasswordButton)
              } },
            { what: "the question again", until: () => shows("newPassword"),
              then: () => {
                  click(pages.primaryButton)
                  test.runs("newPassword")
                  check(flow.sceneTitle.text === "Making a new password", "the yes, got " + flow.sceneTitle.text)
                  test.answer("newPassword", { ok: false, kind: "changed" })
              } },
            { what: "the mailbox changed", until: () => shows("newPassword") && pages.primaryButton.text === "Check again",
              then: () => {
                  click(pages.primaryButton)
                  test.answer("plan", { ok: false, kind: "offline" })
              } },
            { what: "offline: the next try is the check again", until: () => shows("newPassword") && pages.problemBanner.icon === "wifi-off",
              then: () => {
                  click(pages.primaryButton)
                  test.answer("plan", { ok: true, state: "complete", address: "ada@example.com" })
              } },
            { what: "the question for the third time", until: () => shows("exists"), then: () => click(pages.newPasswordButton) },
            { what: "Cancel while the new password is made", until: () => shows("newPassword"),
              then: () => {
                  click(pages.primaryButton)
                  test.runs("newPassword")
                  // The second click of a double click comes to the button that moved under the pointer.
                  secondClick(pages.backButton)
                  check(pages.running === "newPassword", "Cancel is not the end of a double click on the primary")
                  test.answer("newPassword", { ok: false, kind: "not_ready" })
                  check(pages.problemBanner.text.includes("The old password is gone"), "what is lost, got " + pages.problemBanner.text)
                  click(pages.primaryButton)
                  test.runs("newPassword")
                  click(pages.backButton)
                  secondClick(pages.primaryButton)
                  check(pages.running === "", "the primary is not the end of a double click on Cancel")
              } },
            { what: "it says that the old one can be gone", until: () => shows("newPassword") && pages.problemBanner.visible,
              then: () => {
                  check(pages.problemBanner.text.includes("the old password can be gone already"), "got " + pages.problemBanner.text)
                  check(pages.primaryButton.text === "Make a new password", "the way on, got " + pages.primaryButton.text)
                  click(pages.primaryButton)
                  test.answer("newPassword", { ok: true })
                  check(flow.sceneTitle.text === "Your mailbox has a new password", "no question any more, got " + flow.sceneTitle.text)
                  test.answer("save", { ok: false, kind: "failed" })
                  check(flow.sceneTitle.text === "Your mailbox has a new password", "nor after a save that failed, got " + flow.sceneTitle.text)
              } },
            { what: "Back: the token again", until: () => shows("newPassword"), then: () => click(pages.backButton) },
            { what: "one more token", until: () => shows("token"), then: () => test.signIn(test.domains) },
            { what: "one more address", until: () => shows("address"),
              then: () => {
                  click(pages.primaryButton)
                  test.answer("plan", { ok: true, state: "complete", address: "ada@example.com" })
              } },
            { what: "the mailbox once more", until: () => shows("exists") && pages.passwordField.input.activeFocus,
              then: () => {
                  type("0123456789abcdef")
                  click(pages.primaryButton)
                  test.answer("open", { ok: true })
                  check(pages.password === "" && pages.passwordField.text === "", "the password left its field")
                  test.answer("save", { ok: false, kind: "failed" })
                  check(pages.problemBanner.text === "Hyperbox could not save the account. Try again.", "the person has the password, got " + pages.problemBanner.text)
                  click(pages.primaryButton)
                  test.answer("save", { ok: true, id: 9, name: "example.com", tone: 2 })
                  check(flow.connected && pages.primaryButton.text === "Connected", "Connected")
              } },
            { what: "added at once: no first-run sync", until: () => test.addedName === "example.com",
              then: () => {
                  // Settings and the mail can each have an Add account open.
                  second.active = true
                  pages.ready = false
                  pages.start("setUp")
                  pages.setup.setUp()
                  second.item.cloudflare.forget()
                  second.item.cloudflare.setup.opened(JSON.stringify({ ok: true }))
              } },
            { what: "each page has its own calls: the answer of the first one comes", until: () => pages.running === "" && pages.problemKind === "failed",
              then: () => check(!pages.ready, "and not the answer of the other") }
        ]
    }
}
