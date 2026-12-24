import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox
import Hyperbox.Ui

// "Your domain on Cloudflare" in AddAccount's page: the steps that make a mailbox in the person's
// own Cloudflare account (docs/adr/0031) with `CloudflareSetup`, or open the one that is there.
// token | address | plan (blocked: the person changes something on Cloudflare first) | setUp |
// exists (the mailbox is there) | newPassword (it gets another one).
// For a mailbox in use (`mailbox`, from its account's page) the same token page, then:
// update (what changes) | updating (its steps and its end) | removal (what goes, blocked as the
// plan) | removing | answer (why there is no update or no removal).
// AddAccount owns the page: it shows `words` and, once its fade allows, the slot of `shownPage`;
// it calls `primary()` and `back()` for the keys, and goes on by itself after `added`.
// The token and the mailbox password that the person types are here only until they are sent.
ColumnLayout {
    id: root

    // The page whose slot is on show, or "".
    property string shownPage: ""
    // `view` is on show and no fade runs: a click before that is for a page that the person did not
    // see, and it does nothing.
    property bool settled: true
    // The account is saved and AddAccount goes on.
    property bool connected: false
    property string keyringText
    property var openUrl: url => Qt.openUrlExternally(url)
    // The mailbox to update or to delete, { address, purpose: update | remove }; null for a new one.
    property var mailbox: null

    // Back at the first step, or at the end of an update or a removal.
    signal chooserRequested()
    // The mailbox is gone and its account is still here: the person removes that too.
    signal removeAccountRequested()
    // The account is saved, with this name.
    signal added(string name)
    // "Open it": the address is an account already.
    signal openRequested()

    // "" for a new mailbox. A new one can meet a removal that did not end, and finish it.
    property string purpose: mailbox?.purpose ?? ""
    property string page: "token"
    readonly property string view: ["plan", "removal"].includes(page) && blocked ? "blocked" : page
    // The call that runs: signIn | plan | setUp | open | newPassword | save | planUpdate | update |
    // planRemoval | remove, or "".
    property string running: ""
    readonly property bool working: running !== ""
    // The answer with `ok: false` that is on show, or null; and the call that gave the last answer.
    property var problem: null
    property string during: ""
    readonly property string problemKind: problem ? problem.kind : ""

    property string token: ""
    property var domains: []
    property string name: ""
    property string domain: ""
    readonly property string address: mailbox?.address ?? name.trim() + "@" + domain
    property string password: ""

    // The last plan that can start, and the last one that something blocks. Two, so the page that
    // fades out keeps its own.
    property var plan: null
    property var blockedPlan: null
    property bool blocked: false
    // The plan on show is the one `CloudflareSetup` holds.
    property bool planHeld: false
    property bool recordsOpen: false
    // Cloudflare took the token for an update or a removal: a plan that failed starts again with it.
    property bool tokenHeld: false
    property var updatePlan: null
    property var removalPlan: null
    // Why there is no update or no removal: the answer to the plan.
    property var found: null
    // The messages that a removal still deletes, or -1.
    property real mailLeft: -1
    // How an update or a removal ended: done | wentBack, or "".
    property string outcome: ""

    // The step the set-up is in, and that it ended there before its end.
    property string at: ""
    property bool halted: false
    // The mailbox works, and Hyperbox saves its account.
    property bool ready: false
    // The mailbox is ready in the step `finish`: a stop there can lose its password.
    readonly property bool canStop: running !== "save" && !(running === "setUp" && at === "finish") && !goesOn
    // From the upload on, only Hyperbox can go back when the new version does not work: the person can
    // close the page, and the update goes on.
    readonly property bool goesOn: running === "update" && begun
    // The update or the removal changed something on Cloudflare.
    readonly property bool begun: !["", "check"].includes(at)
    // A removal took the rule for the address away, this one or one before it.
    readonly property bool ruleGone: removalPlan !== null && !(removalPlan.goes.some(p => p.part === "rule") && ["", "check", "mark", "rule"].includes(at))

    readonly property bool needsToken: page !== "token" && ["refused", "permission"].includes(problemKind)
    readonly property bool needsPlan: page === "plan" || page === "removal" ? blocked || !planHeld
        : page === "token" ? tokenHeld && (problem !== null || token === "")
        : page === "update" ? !planHeld : page === "answer" ? true
        : page === "updating" || page === "removing" ? (halted && problemKind !== "keyring") || outcome === "wentBack"
        : page === "setUp" ? halted && problemKind !== "keyring"
        : page === "exists" || page === "newPassword" ? !planHeld || problemKind === "changed" : false
    readonly property var domainAnswer: domains.find(d => d.name === domain) ?? null
    // What on this page the last answer says is wrong: token | name | domain | password, or "".
    readonly property string wrong: ({
        token: { not_token: "token", refused: "token", permission: "token", no_domains: "token", no_domain: "token", no_mailbox: "token" },
        address: { address: "name", duplicate: "name", no_domain: "domain" },
        exists: { password: "password" }
    })[page]?.[problemKind] ?? ""
    // A field or the token's card says what is wrong with it. A mailbox that the person signed in to
    // keeps its password also when the save fails.
    readonly property var banner: problem === null || (wrong !== "" && problemKind !== "duplicate") ? null
        : cloudflareWords.problem(problem, during === "save" && page === "exists" ? "saveSignedIn" : during, address, keyringText)

    // The plan has no part and no record left: an earlier set-up stopped just before its end.
    readonly property bool nothingNew: plan !== null && partsList.steps.length === 0 && recordsCard.records.length === 0
    // What the open DNS records add to the height of the page.
    readonly property real recordsHeight: recordsCard.visible && recordsOpen ? recordsList.implicitHeight + 12 : 0

    // For the tests: the controls they click and read.
    readonly property alias setup: setup
    readonly property alias tokenCard: tokenCard
    readonly property alias tokenField: tokenField
    readonly property alias nameField: nameField
    readonly property alias domainField: domainField
    readonly property alias partsList: partsList
    readonly property alias recordsCard: recordsCard
    readonly property alias recordRows: recordRows
    readonly property alias warningsList: warningsList
    readonly property alias blockerCards: blockerCards
    readonly property alias setUpSteps: setUpSteps
    readonly property alias updateCard: updateCard
    readonly property alias removal: removal
    readonly property alias answerCard: answerCard
    readonly property alias passwordField: passwordField
    readonly property alias problemBanner: problemBanner
    readonly property alias primaryButton: primaryButton
    readonly property alias newPasswordButton: newPasswordButton
    readonly property alias backButton: backButton
    readonly property alias pressed: pressed

    // The title and the line under the scene.
    readonly property var words: {
        const shown = cloudflareWords.breakable(address)
        const later = qsTr("What is done stays.\nThe next try goes on from there.")
        switch (view) {
        case "token": if (purpose !== "") return [purpose === "update" ? qsTr("Update your mailbox") : qsTr("Delete your mailbox"), shown + "\n"
            + (running === "planUpdate" ? qsTr("Hyperbox looks at the mailbox…")
                : running === "planRemoval" ? qsTr("Hyperbox looks at each Worker of the account…")
                : purpose === "update" ? qsTr("Hyperbox shows the new version before it changes anything.")
                : qsTr("Hyperbox shows what goes before it deletes anything."))]
            return [qsTr("Connect Cloudflare"),
            qsTr("Hyperbox makes a mailbox in your own Cloudflare account. Your mail stays there.")]
        case "address": return [qsTr("Choose your address"), running === "plan"
            ? qsTr("Hyperbox looks at the domain on Cloudflare…") : qsTr("The mailbox is for this one address.")]
        case "plan": return [nothingNew ? qsTr("Finish your mailbox") : qsTr("Check what Hyperbox adds"), shown]
        case "blocked": return [qsTr("Change this on Cloudflare first"), shown]
        // Two lines, as while it runs: the steps stay in their place.
        case "setUp": return ready || connected ? [qsTr("Your mailbox is ready"), shown + "\n" + qsTr("It receives and sends mail now.")]
            : !halted ? [qsTr("Setting up your mailbox"), qsTr("This takes about 2 minutes.\nIf you stop, the next try goes on from there.")]
            : [qsTr("The set-up stopped"), problemKind === "keyring" ? qsTr("Nothing changed on Cloudflare.") : later]
        case "update": return [updatePlan?.now === null ? qsTr("Finish the update") : qsTr("A new version is ready"), shown]
        case "updating": return outcome === "done" ? [qsTr("Your mailbox is up to date"), shown + "\n" + qsTr("Version %1 is in use.").arg(updatePlan.then)]
            : outcome === "wentBack" ? [qsTr("The new version did not work"), updatePlan.now === null ? qsTr("The version before is in use again.\nYour mail is as it was.")
                : qsTr("Version %1 is in use again.\nYour mail is as it was.").arg(updatePlan.now)]
            : !halted ? [qsTr("Updating your mailbox"), goesOn ? qsTr("This takes about a minute.\nIf you close this page, Hyperbox goes on.") : qsTr("This takes about a minute.\nYour mail stays as it is.")]
            : [qsTr("The update stopped"), !begun ? qsTr("Nothing changed on Cloudflare.\nYou can try again at any time.") : later]
        case "removal": return [removalPlan?.resumes ? qsTr("Finish the removal") : qsTr("Check what goes"), shown]
        case "removing": return outcome === "done" ? [qsTr("Your mailbox is deleted"), shown + "\n"
                + (mailbox !== null ? qsTr("The account is gone from this computer too.") : qsTr("The address is free for a new mailbox."))]
            : problemKind === "account" ? [qsTr("Your mailbox is deleted"), shown + "\n" + qsTr("The account is still on this computer.")]
            : !halted ? [qsTr("Deleting your mailbox"), begun ? qsTr("A large mailbox takes some minutes.\nIf you leave this page, Hyperbox goes on.")
                : qsTr("A large mailbox takes some minutes.\nIf you leave this page now, Hyperbox stops.")]
            : [qsTr("The removal stopped"), !begun && !removalPlan.resumes ? qsTr("Nothing is deleted.\nYou can try again at any time.")
                // The mark comes first, and only the step after it says that it is there.
                : at === "mark" && !removalPlan.resumes ? qsTr("Hyperbox may have marked the mailbox for its end.\nThe next try goes on from there.")
                : ruleGone ? qsTr("You cannot keep this mailbox any more, and it gets no new mail. The next try goes on from there.")
                : qsTr("You cannot keep this mailbox any more.\nThe next try goes on from there.")]
        case "answer": return [cloudflareWords.answer(found, purpose).title, shown]
        case "exists": return [qsTr("This mailbox is there already"), shown]
        default: return ready || connected ? [qsTr("Your mailbox has a new password"), shown]
            : running === "newPassword" ? [qsTr("Making a new password"), qsTr("This can take some minutes.")]
            : [qsTr("Make a new password?"), shown]
        }
    }

    readonly property string primaryText: connected ? qsTr("Connected")
        : needsToken ? qsTr("Use another token")
        : outcome === "done" ? qsTr("Done")
        : removesAccount ? qsTr("Remove account")
        : page === "answer" ? (found.state === "up_to_date" ? qsTr("Done") : found.state === "removing" ? qsTr("Finish the removal") : qsTr("Check again"))
        : page === "removal" && !needsPlan ? qsTr("Delete the mailbox and its mail")
        : page === "update" && !needsPlan ? qsTr("Update mailbox")
        : outcome === "wentBack" ? qsTr("Try again")
        : ready ? qsTr("Try again")
        : problemKind === "duplicate" ? qsTr("Open it")
        : page === "plan" ? (needsPlan ? qsTr("Check again") : qsTr("Set up mailbox"))
        : runs && problemKind === "stopped" ? qsTr("Continue")
        : problemKind === "changed" ? (runs ? qsTr("Show the new plan") : qsTr("Check again"))
        : ["offline", "busy", "failed", "not_ready", "keyring", "refused", "permission", "password"].includes(problemKind) && (page !== "token" || !wrong) ? qsTr("Try again")
        : needsPlan && !runs ? qsTr("Check again")
        : page === "exists" ? qsTr("Sign in")
        : page === "newPassword" ? qsTr("Make a new password")
        : qsTr("Continue")
    // The page of a set-up, an update or a removal that runs or ended.
    readonly property bool runs: ["setUp", "updating", "removing"].includes(page)
    // The mailbox is not on Cloudflare any more, and its account is here.
    readonly property bool removesAccount: mailbox !== null && (problemKind === "account" || page === "answer" && found?.state === "no_mailbox")
    readonly property string loadingText: running === "signIn" || running === "open" ? qsTr("Signing in…")
        : ["plan", "planUpdate", "planRemoval"].includes(running) ? qsTr("Checking…") : running === "setUp" ? qsTr("Setting up…")
        : running === "update" ? qsTr("Updating…") : running === "remove" ? qsTr("Deleting…")
        : running === "newPassword" ? qsTr("Working…") : qsTr("Connecting…")
    readonly property bool primaryEnabled: {
        if (connected) return true
        if (working) return false
        if (needsToken || needsPlan || ready) return true
        if (page === "removal") return removal.agreed
        if (page === "token") return token.trim() !== ""
        if (page === "address") return name.trim() !== "" && domain !== ""
        return page !== "exists" || password !== ""
    }

    // ---- Actions ----

    function primary() {
        if (!settled || !primaryEnabled || connected || pressed.running) return
        pressed.restart()
        if (needsToken) return toToken()
        if (ready) return save()
        if (outcome === "done" || page === "answer" && found.state === "up_to_date") return end()
        if (removesAccount) return removeAccountRequested()
        if (page === "answer" && found.state === "removing") return finishRemoval()
        if (problemKind === "duplicate") return openRequested()
        if (needsPlan) return check()
        switch (page) {
        case "token":
            // The missing permissions stay to read until the answer.
            start("signIn", problemKind === "permission")
            return setup.signIn(token.trim())
        case "address": return check()
        case "plan":
        case "setUp":
            at = ""
            halted = false
            start("setUp")
            page = "setUp"
            return setup.setUp()
        case "update":
        case "updating":
            at = ""
            halted = false
            start("update")
            page = "updating"
            return setup.update()
        case "removal":
            at = ""
            halted = false
            mailLeft = -1
            start("remove")
            page = "removing"
            return setup.remove(removal.dmarcToo)
        case "exists":
            start("open")
            return setup.openMailbox(password)
        case "newPassword":
            start("newPassword")
            return setup.newPassword()
        }
    }
    // `keepsProblem`: what the page says stays until the answer.
    function start(call, keepsProblem) {
        if (!keepsProblem) problem = null
        running = call
    }
    // The plan, from the address or again. A set-up that stopped keeps saying why.
    function check() {
        planHeld = false
        start({ update: "planUpdate", remove: "planRemoval" }[purpose] ?? "plan", runs)
        if (purpose === "update") setup.planUpdate(address)
        else if (purpose === "remove") setup.planRemoval(address)
        else setup.plan(address)
    }
    // A removal that did not end is in the way of a set-up or an update.
    function finishRemoval() {
        purpose = "remove"
        check()
    }
    // The end of an update or a removal: the account's page again, or the chooser.
    function end() {
        forget()
        chooserRequested()
        if (mailbox !== null) return
        purpose = ""
        page = "token"
    }
    function save() {
        start("save")
        setup.saveAgain()
    }
    // The token step again. What the last answer says about the token stays on show.
    function toToken() {
        const said = needsToken ? problem : null
        forget()
        problem = said
        page = "token"
    }
    // Nothing of the flow stays, here or in `setup`.
    function forget() {
        setup.leave()
        running = ""
        problem = null
        ready = false
        planHeld = false
        tokenHeld = false
        token = ""
        outcome = ""
    }
    // The token opens no such mailbox: its page says so.
    function refuseToken(answer) {
        forget()
        problem = answer
        page = "token"
    }
    // The password that the person typed is only for its page.
    onPageChanged: if (page !== "exists") password = ""

    // Cancel, Stop and Back are one button in one place, and a banner that comes or goes moves it to
    // the place of the primary. So a double click or a double Esc is one press: the second one could
    // drop the token, which Cloudflare shows only once, or run the other button.
    Timer {
        id: pressed
        interval: Application.styleHints.mouseDoubleClickInterval
    }
    function back() {
        if (!settled || !(canStop || goesOn) || pressed.running) return
        pressed.restart()
        if (goesOn || outcome !== "") return end()
        if (working) {
            if (!setup.stop()) return
            // A stop here leaves something on Cloudflare: the page says what.
            if (["setUp", "newPassword", "update", "remove"].includes(running)) {
                halted = running !== "newPassword"
                during = running
                problem = { kind: "stopped" }
            }
            running = ""
            return
        }
        // The token went when the mailbox was ready.
        if (ready) return toToken()
        // The person ended it: the way back is the account's page, not the token.
        if (mailbox !== null && runs) return end()
        problem = null
        switch (page) {
        case "token": return end()
        case "address": return toToken()
        case "newPassword":
            page = "exists"
            return
        default:
            if (mailbox !== null) return toToken()
            purpose = ""
            page = "address"
        }
    }

    function answer(json) {
        const answer = JSON.parse(json)
        during = running
        running = ""
        problem = answer.ok ? null : answer
        return answer
    }
    // The answer to the plan of an update or a removal, or null when it has no plan and no page to show.
    function planAnswer(json) {
        const answer = root.answer(json)
        if (!answer.ok) {
            if (answer.kind === "no_domain" || page === "token" && ["refused", "permission"].includes(answer.kind)) refuseToken(answer)
            return null
        }
        outcome = ""
        if (purpose === "update" && answer.state === "no_mailbox") {
            refuseToken({ kind: "no_mailbox" })
            return null
        }
        planHeld = true
        if (["update", "removal"].includes(answer.state)) return answer
        found = answer
        page = "answer"
        return null
    }
    CloudflareSetup {
        id: setup
        onSignedIn: json => {
            if (root.running !== "signIn") return
            const answer = root.answer(json)
            if (!answer.ok) return
            root.token = ""
            if (root.purpose !== "") {
                root.tokenHeld = true
                return root.check()
            }
            root.domains = answer.domains
            if (!root.domainAnswer) root.domain = answer.domains[0].name
            root.page = "address"
        }
        onPlanned: json => {
            if (root.running !== "plan") return
            const answer = root.answer(json)
            if (!answer.ok) {
                // Its fields say what is wrong with the address.
                if (["address", "no_domain"].includes(answer.kind)) root.page = "address"
                return
            }
            root.planHeld = true
            if (answer.state === "complete") {
                root.page = "exists"
                return
            }
            root.blocked = answer.blockers.length > 0
            if (root.blocked) root.blockedPlan = answer
            else root.plan = answer
            root.recordsOpen = false
            root.page = "plan"
        }
        onUpdatePlanned: json => {
            if (root.running !== "planUpdate") return
            const answer = root.planAnswer(json)
            if (answer?.state === "update") {
                root.updatePlan = answer
                root.page = "update"
            }
        }
        onRemovalPlanned: json => {
            if (root.running !== "planRemoval") return
            const answer = root.planAnswer(json)
            if (answer?.state !== "removal") return
            root.blocked = answer.blockers.length > 0
            if (root.blocked) root.blockedPlan = answer
            else root.removalPlan = answer
            root.recordsOpen = false
            root.page = "removal"
        }
        onStepStarted: step => { if (["setUp", "update", "remove"].includes(root.running)) root.at = step }
        onMailLeft: count => { if (root.running === "remove") root.mailLeft = count }
        onUpdated: json => {
            if (root.running !== "update") return
            const answer = root.answer(json)
            root.halted = !answer.ok
            if (answer.ok) root.outcome = answer.state === "done" ? "done" : "wentBack"
        }
        onRemoved: json => {
            if (root.running !== "remove") return
            const answer = root.answer(json)
            root.halted = !answer.ok
            if (answer.ok) root.outcome = "done"
        }
        onOpened: json => {
            if (!["setUp", "open", "newPassword"].includes(root.running)) return
            const setUp = root.running === "setUp"
            const answer = root.answer(json)
            if (!answer.ok) {
                root.halted = setUp
                return
            }
            root.password = ""
            root.ready = true
            root.start("save")
        }
        onSaved: json => {
            if (root.running !== "save") return
            const answer = JSON.parse(json)
            if (answer.ok) root.added(answer.name)
            root.answer(json)
        }
    }
    Component.onDestruction: setup.leave()

    // What the person cannot get back comes first.
    function mailFirst(goes) {
        const isData = p => ["bucket", "calendar"].includes(p.part)
        return goes.filter(isData).concat(goes.filter(p => !isData(p)))
    }

    // What the person typed changes: what the last answer said about it goes. The missing
    // permissions stay to read while a new token comes in.
    function edited() {
        if (!working && problemKind !== "permission") problem = null
    }

    // Enter runs the button that has the focus, else the primary action. The plan needs a clear yes,
    // and a small window shows only its top: Enter first goes to the primary, which scrolls there. In a
    // removal it goes to the address first.
    function enter(item) {
        if (!settled) return
        if (item instanceof T.AbstractButton) item.clicked()
        else if (view === "plan" && !needsPlan) primaryButton.forceActiveFocus(Qt.TabFocusReason)
        else if (view === "removal" && !needsPlan)
            (removal.agreed ? primaryButton : removal.addressField.input).forceActiveFocus(Qt.TabFocusReason)
        else primary()
    }

    // What the last answer says is wrong, with its text selected. Else the page's first field, or its
    // primary action when only that is left to do. The plan starts at its top with nothing in focus.
    // The new password needs a clear yes: Back has the focus there.
    function focusPage(reason) {
        if (["plan", "removal"].includes(shownPage) && !needsPlan) return
        if (wrong === "domain") return domainField.trigger.forceActiveFocus(reason)
        const field = wrong !== "" ? ({ token: tokenField, name: nameField, password: passwordField })[wrong]
            : problem || needsPlan || ready ? null
            : ({ token: tokenField, address: nameField, exists: passwordField })[shownPage] ?? null
        if (field === null) {
            const asks = shownPage === "newPassword" && (!problem || problemKind === "stopped") && !ready && !needsPlan
            return (asks ? backButton : primaryButton).forceActiveFocus(reason)
        }
        field.input.forceActiveFocus()
        if (wrong !== "") field.input.selectAll()
    }

    CloudflareWords { id: cloudflareWords }

    visible: shownPage !== ""
    spacing: 14

    // ---- token ----

    Banner {
        visible: root.shownPage === "token" && root.purpose === "" && tokenCard.missing === null
        Layout.fillWidth: true
        icon: "info"
        text: qsTr("Your account needs R2 and the Workers Paid plan. Cloudflare charges you for the plan.")
    }
    // The link fills in each permission. When Cloudflare's page left one out, the person adds it there:
    // the page has one policy for the accounts and one for the domains.
    HelpCard {
        id: tokenCard
        readonly property var missing: root.problemKind === "permission" ? cloudflareWords.missing(root.problem.permissions) : null
        visible: root.shownPage === "token"
        Layout.fillWidth: true
        icon: missing ? "alert" : ""
        tone: missing ? "warning" : ""
        title: missing?.title ?? qsTr("Make a token")
        text: missing ? qsTr("Missing: %1.").arg(missing.names) : ""
        headAction: qsTr("Open Cloudflare")
        steps: (missing ? [qsTr("If a policy does not show what is missing, select its pencil and add it.")]
                : [qsTr("Open Cloudflare. The page has what Hyperbox needs filled in.")])
            .concat([[qsTr("Select "), { strong: "Continue to summary" }, qsTr(", then "), { strong: "Create\u00a0token" }, "."],
                qsTr("Copy the token and paste it below.")])
        onHeadActionClicked: root.openUrl(setup.tokenPage())
    }
    TextField {
        id: tokenField
        visible: root.shownPage === "token"
        Layout.fillWidth: true
        label: qsTr("API token")
        icon: "lock"
        echoMode: TextInput.Password
        readOnly: root.working
        hint: root.tokenHeld && !root.working && root.problem === null && text === "" ? qsTr("Hyperbox still has the token. Select Check again, or paste another one.")
            : root.purpose === "update" ? qsTr("Hyperbox uses the token for this update only and does not keep it.")
            : root.purpose === "remove" ? qsTr("Hyperbox uses the token for this removal only and does not keep it.")
            : qsTr("Hyperbox uses the token for the set-up only and does not keep it.")
        error: root.page !== "token" ? ""
            : root.problemKind === "not_token" ? qsTr("This is not a Cloudflare token. Copy the whole token again.")
            : root.problemKind === "refused" ? qsTr("Cloudflare does not accept this token. Copy it again, or make a new one.")
            : root.problemKind === "no_domains" ? qsTr("This token opens no domain. On Cloudflare, add your domain to its Zone policy.")
            : root.problemKind === "no_domain" ? qsTr("This token does not open the domain of the mailbox. Make it in the Cloudflare account that has the domain.")
            : root.problemKind === "no_mailbox" ? qsTr("The Cloudflare account of this token has no such mailbox. Make the token in the account that has it.")
            : ""
        text: root.token
        onTextChanged: if (text !== root.token) {
            root.token = text
            if (text !== "") root.tokenHeld = false
            root.edited()
        }
    }

    // ---- address ----

    TextField {
        id: nameField
        visible: root.shownPage === "address"
        Layout.fillWidth: true
        label: qsTr("Name")
        icon: "mail"
        placeholderText: qsTr("you")
        readOnly: root.working
        hint: root.name.trim() === "" ? qsTr("The part before the @ of your address.") : cloudflareWords.breakable(root.address)
        error: root.problemKind === "address" ? qsTr("Use letters, digits, dots, hyphens and underscores, with no dot at the start or the end and no two dots together. The name can have 64 characters, the whole address 90.") : ""
        text: root.name
        onTextChanged: if (text !== root.name) {
            root.name = text
            root.edited()
        }
    }
    Select {
        id: domainField
        visible: root.shownPage === "address"
        Layout.fillWidth: true
        label: qsTr("Domain")
        enabled: !root.working
        options: root.domains.map(d => ({ value: d.name, label: d.name, icon: "globe", hint: d.active ? "" : qsTr("not active") }))
        value: root.domain
        hint: root.domainAnswer?.active === false ? qsTr("This domain is not active on Cloudflare yet.") : ""
        error: root.problemKind === "no_domain" ? qsTr("The token does not open this domain any more. Choose another one.") : ""
        onActivated: value => {
            root.domain = value
            root.edited()
        }
    }

    // ---- plan ----

    Banner {
        visible: root.shownPage === "plan" && root.plan.resumes
        Layout.fillWidth: true
        icon: "info"
        text: root.nothingNew ? qsTr("An earlier set-up made each part. Hyperbox now tests the mailbox with a message to itself, then finishes it.")
            : qsTr("An earlier set-up stopped part-way. This one goes on from there.")
    }
    Banner {
        visible: root.shownPage === "removal" && root.removalPlan.resumes
        Layout.fillWidth: true
        icon: "info"
        text: qsTr("An earlier removal stopped part-way. This is what is left.")
    }
    ColumnLayout {
        visible: ["plan", "removal"].includes(root.shownPage) && partsList.steps.length > 0
        Layout.fillWidth: true
        spacing: 8
        Label {
            Layout.fillWidth: true
            style: Theme.text.labelSm
            color: Theme.fgMuted
            wrapMode: Text.WordWrap
            text: recordsCard.goes ? qsTr("Goes from the Cloudflare account %1").arg(root.removalPlan.account)
                : qsTr("New in the Cloudflare account %1").arg(root.plan?.account ?? "")
        }
        SetupSteps {
            id: partsList
            Layout.fillWidth: true
            steps: recordsCard.goes ? root.mailFirst(root.removalPlan.goes).map(cloudflareWords.goes)
                : (root.plan?.parts ?? []).filter(p => !p.exists).map(cloudflareWords.part)
        }
    }
    HelpCard {
        id: recordsCard
        // The records that a removal deletes, not the new ones of a set-up.
        readonly property bool goes: root.shownPage === "removal"
        readonly property var records: (goes ? root.removalPlan : root.plan)?.records ?? []
        visible: ["plan", "removal"].includes(root.shownPage) && records.length > 0
        Layout.fillWidth: true
        title: goes ? (records.length === 1 ? qsTr("1 DNS record goes") : qsTr("%1 DNS records go").arg(records.length))
            : records.length === 1 ? qsTr("1 new DNS record") : qsTr("%1 new DNS records").arg(records.length)
        subtitle: goes ? qsTr("Every other record stays as it is.") : qsTr("The records you have stay as they are.")
        headAction: root.recordsOpen ? qsTr("Hide") : qsTr("Show")
        headIcon: ""
        headButton.Accessible.name: root.recordsOpen ? qsTr("Hide the DNS records") : qsTr("Show the DNS records")
        onHeadActionClicked: root.recordsOpen = !root.recordsOpen
        ColumnLayout {
            id: recordsList
            visible: root.recordsOpen
            Layout.fillWidth: true
            spacing: 10
            Repeater {
                id: recordRows
                model: recordsCard.records
                delegate: ColumnLayout {
                    id: record
                    required property var modelData
                    readonly property string value: (modelData.priority === null ? "" : modelData.priority + " ") + modelData.content
                    Layout.fillWidth: true
                    spacing: 2
                    Label {
                        Layout.fillWidth: true
                        style: Theme.text.labelSm
                        wrapMode: Text.WordWrap
                        text: record.modelData.kind + "  " + cloudflareWords.breakable(record.modelData.name)
                    }
                    // A key has hundreds of characters and no space.
                    Label {
                        Layout.fillWidth: true
                        style: Theme.text.caption
                        color: Theme.fgMuted
                        wrapMode: Text.Wrap
                        text: record.value
                    }
                }
            }
        }
    }
    SetupSteps {
        id: warningsList
        visible: root.shownPage === "plan" && steps.length > 0
        Layout.fillWidth: true
        steps: (root.plan?.warnings ?? []).map(cloudflareWords.warning)
    }

    CloudflareRemoval {
        id: removal
        visible: root.shownPage === "removal"
        Layout.fillWidth: true
        words: cloudflareWords
        plan: root.removalPlan
    }

    Repeater {
        id: blockerCards
        model: root.blockedPlan ? cloudflareWords.blockers(root.blockedPlan) : []
        delegate: HelpCard {
            required property var modelData
            visible: root.shownPage === "blocked"
            Layout.fillWidth: true
            icon: "alert"
            tone: "warning"
            title: modelData.title
            text: modelData.text
            facts: modelData.facts
            actions: modelData.removing ? [{ label: qsTr("Finish the removal"), icon: "" }]
                : modelData.permission
                ? [{ label: qsTr("Open Cloudflare") }, { label: qsTr("Use another token"), icon: "", ghost: true }]
                : [{ label: qsTr("Open Cloudflare") }]
            onActionClicked: index => {
                if (modelData.removing) {
                    if (root.settled && !root.working) root.finishRemoval()
                } else if (index === 0) root.openUrl(modelData.page)
                else if (root.settled) root.toToken()
            }
        }
    }

    // ---- update, answer ----

    HelpCard {
        id: updateCard
        visible: root.shownPage === "update"
        Layout.fillWidth: true
        title: qsTr("What changes")
        text: root.updatePlan?.now === null ? qsTr("The mailbox does not work now, for example because an update stopped part-way. Hyperbox sends the new version, or goes back to the one before.")
            : qsTr("Only the code of the mailbox. Your mail, your folders and the password stay as they are. Mail that comes in that moment is sent again by its sender.")
        facts: root.updatePlan === null ? [] : [
            { label: qsTr("Now"), value: root.updatePlan.now === null ? qsTr("does not work") : qsTr("Version %1").arg(root.updatePlan.now) },
            { label: qsTr("Then"), value: qsTr("Version %1").arg(root.updatePlan.then) },
            { label: qsTr("New"), value: cloudflareWords.news(root.updatePlan.now, root.updatePlan.then) },
            { label: qsTr("Account"), value: root.updatePlan.account }
        ].filter(fact => fact.value !== "")
    }
    HelpCard {
        id: answerCard
        readonly property var says: root.found ? cloudflareWords.answer(root.found, root.purpose) : null
        readonly property bool good: root.found?.state === "up_to_date"
        visible: root.shownPage === "answer"
        Layout.fillWidth: true
        icon: good ? "check" : "alert"
        tone: good ? "success" : "warning"
        title: says?.head ?? ""
        text: says?.text ?? ""
        actions: says?.page ? [{ label: qsTr("Open Cloudflare") }] : []
        onActionClicked: root.openUrl(says.page)
    }

    // ---- setUp, updating, removing ----

    SetupSteps {
        id: setUpSteps
        visible: ["setUp", "updating", "removing"].includes(root.shownPage)
        Layout.fillWidth: true
        steps: {
            const all = root.shownPage === "updating" ? cloudflareWords.updateSteps
                : root.shownPage === "removing" ? cloudflareWords.removalSteps : cloudflareWords.steps
            // The mailbox is gone too when only its account could not be removed.
            const ended = root.ready || root.connected || root.outcome !== "" || root.problemKind === "account"
            const at = ended ? all.length : all.findIndex(s => s.step === root.at)
            const wentBack = root.outcome === "wentBack" || root.at === "back"
            const goes = root.shownPage === "removing" ? root.removalPlan.goes.map(p => p.part) : []
            // Only what this one does: a removal does not touch the domain when its parts stay.
            const does = step => step === "back" ? wentBack
                : step === "discovery" && goes.length > 0 ? goes.includes("discovery")
                : step === "domain" ? ["sending", "routing", "dmarc"].some(p => goes.includes(p)) || removal.dmarcToo : true
            return all.map((s, i) => Object.assign({}, s, {
                state: s.step === "answer" && root.shownPage === "updating" && wentBack ? "warn"
                    : i < at ? "done" : i > at ? "wait" : root.halted ? "warn" : "run",
                meta: i < at ? "" : s.step === "mail" && i === at && root.mailLeft >= 0 ? cloudflareWords.left(root.mailLeft) : s.meta ?? ""
            })).filter(s => does(s.step))
        }
    }
    Banner {
        visible: root.shownPage === "removing" && root.outcome === "done"
        Layout.fillWidth: true
        icon: "info"
        text: qsTr("On your other computers the account stops with a sign-in or a not found error. Remove it there too.")
    }

    // ---- exists, newPassword ----

    TextField {
        id: passwordField
        visible: root.shownPage === "exists"
        Layout.fillWidth: true
        label: qsTr("Mailbox password")
        icon: "lock"
        echoMode: TextInput.Password
        readOnly: root.working || root.ready || root.connected
        hint: qsTr("The computer that made the mailbox can have it in its keyring. If no computer has it, make a new password.")
        error: root.problemKind === "password" ? qsTr("The mailbox does not accept this password. Copy it again, or make a new one.") : ""
        text: root.password
        onTextChanged: if (text !== root.password) {
            root.password = text
            root.edited()
        }
    }
    Banner {
        visible: root.shownPage === "newPassword"
        Layout.fillWidth: true
        tone: "warning"
        icon: "alert"
        text: qsTr("The old password stops at once: your other computers must sign in to this mailbox again. Your mail stays.")
    }

    Banner {
        id: problemBanner
        visible: root.banner !== null
        Layout.fillWidth: true
        tone: root.banner?.tone ?? ""
        icon: root.banner?.icon ?? "alert"
        text: root.banner?.text ?? ""
    }
    Label {
        visible: ["plan", "update", "removal"].includes(root.shownPage) && !root.needsPlan
        Layout.fillWidth: true
        horizontalAlignment: Text.AlignHCenter
        style: Theme.text.caption
        color: Theme.fgMuted
        wrapMode: Text.WordWrap
        text: root.shownPage === "removal" ? qsTr("Nothing goes before you select Delete the mailbox and its mail.")
            : root.shownPage === "update" ? qsTr("Nothing changes before you select Update mailbox.")
            : qsTr("Nothing changes before you select Set up mailbox.")
    }

    // The primary action full width, the others under it as large ghosts.
    ColumnLayout {
        Layout.fillWidth: true
        Layout.topMargin: 4
        spacing: 6
        Button {
            id: primaryButton
            Layout.fillWidth: true
            variant: root.shownPage === "removal" && !root.needsPlan ? "danger" : "primary"
            size: "lg"
            icon.name: root.connected ? "check" : ""
            enabled: root.primaryEnabled
            loading: root.working && !root.connected
            loadingLabel: root.loadingText
            text: root.primaryText
            onClicked: root.primary()
        }
        Button {
            id: newPasswordButton
            visible: root.shownPage === "exists" && !root.ready && !root.connected
            Layout.fillWidth: true
            variant: "ghost"
            size: "lg"
            text: qsTr("Make a new password")
            enabled: !root.working && !root.needsToken && !root.needsPlan
            onClicked: {
                if (!root.settled) return
                root.problem = null
                root.page = "newPassword"
            }
        }
        Button {
            id: backButton
            // At the end there is only one way on.
            visible: root.outcome !== "done"
            // Without its place, a tall page would move down while "Connected" shows.
            opacity: root.connected ? 0 : 1
            Accessible.ignored: root.connected
            Layout.fillWidth: true
            variant: "ghost"
            size: "lg"
            text: root.goesOn || root.outcome !== "" || root.mailbox !== null && root.runs && !root.working ? qsTr("Close")
                : ["setUp", "update", "remove"].includes(root.running) ? qsTr("Stop") : root.working ? qsTr("Cancel") : qsTr("Back")
            enabled: (root.canStop || root.goesOn) && !root.connected
            onClicked: root.back()
        }
    }
}
