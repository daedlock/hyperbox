import QtQuick
import Hyperbox
import Hyperbox.Ui

// Aliases in a composition (docs/adr/0031): "Hide my address" in From. An alias takes one click;
// an account's first one opens the setup (AliasSetup). The message never leaves from the real
// address by itself: mail from an alias that is not made yet waits in the Outbox, and a setup that
// stopped keeps it here until the person chooses.
Item {
    id: root

    required property Item compose

    AliasCalls { id: calls }

    // The drafts that wait for their alias: draftId → true.
    property var making: ({})
    function wait(draftId, on) { making = Object.assign({}, making, { [draftId]: on }) }

    // The person that the mail is for: the first one in To.
    function person(state) {
        const to = state?.recipients?.find(r => !r.field || r.field === "to") ?? state?.recipients?.[0]
        return to ? String(to.name || to.email) : ""
    }
    // FromField's `offer` for a composition.
    function offerFor(state, setupOpen) {
        if (!state || state.account < 0 || !compose.account(state.account)) return null
        return { step: calls.view(state.account).step, busy: !!making[state.draftId], setupOpen: setupOpen }
    }

    // A setup that stopped keeps the message here: Send goes to its "Try again".
    function holds(state, form) {
        const sender = compose.senderOf(state)
        if (!sender?.hosted?.pending || !["lost", "problem"].includes(calls.view(sender.account).step)) return false
        form.fromField.notice.focusAction()
        return true
    }
    // The alias takes the name of the person who gets its first message.
    function leaves(state) {
        const sender = compose.senderOf(state)
        if (sender?.hosted && sender.hosted.note === "" && person(state) !== "")
            calls.run("note", { account: sender.account, id: sender.hosted.id, note: person(state) })
    }

    // What FromField asks for the composition of `host` (as ComposeFlow.chooseFrom).
    function ask(host, what) {
        const state = compose.stateOf(host)
        if (!state || state.account < 0) return
        const account = state.account
        const ready = calls.view(account).ready
        switch (what) {
        case "near":
            // Made before the click, so the setup opens at once.
            if (!ready) compose.popupsOf(host).prepareAliasSetup()
            return
        case "hide": return ready ? hide(host, state) : setUp(host, state)
        case "retry": return calls.run("retry", { account })
        case "real": return useReal(account)
        }
    }

    function setUp(host, state) {
        const setup = compose.popupsOf(host).aliasSetup()
        setup.draftId = state.draftId
        setup.start({
            account: compose.account(state.account), person: person(state),
            origin: compose.isReply(state.kind) && person(state) !== "" ? "reply" : "message"
        })
    }

    // The alias this person knows already, else a new one.
    function hide(host, state) {
        const { draftId, account } = state
        if (making[draftId]) return
        const who = person(state)
        const has = who === "" ? null : compose.senders.find(s => s.account === account && s.hosted?.enabled
            && s.hosted.note.toLowerCase() === who.toLowerCase())
        if (has) return compose.chooseFrom(host, has.address)
        const before = compose.senderOf(state).address
        wait(draftId, true)
        calls.run("make", { account, name: "", note: who }, (error, alias) => {
            wait(draftId, false)
            if (error !== "") {
                return compose.notify(error === "offline" ? qsTr("You are offline. Try again later")
                    : error === "full" ? qsTr("You have as many aliases as an inbox can have")
                    : error === "many" ? qsTr("You made many aliases today. Make more tomorrow")
                    : qsTr("Hyperbox could not make the alias. Try again"), compose.slotOf(host))
            }
            choose(draftId, alias.address)
            compose.showToast({ icon: "alias", message: who ? qsTr("Made an alias for %1").arg(who) : qsTr("Made an alias"), action: qsTr("Undo"), undo: true }, () => {
                choose(draftId, before)
                calls.run("remove", { account, id: alias.id })
            }, compose.slotOf(host))
        })
    }

    // The composition of `draftId` is from `address`, as soon as the account has it.
    property var choice: null
    function choose(draftId, address) {
        choice = { draftId, address }
        settle()
    }
    function settle() {
        if (!choice || !compose.senderAt(choice.address)) return
        const { draftId, address } = choice
        choice = null
        const host = compose.hostWhere(s => s.draftId === draftId)
        if (host) compose.chooseFrom(host, address)
    }
    Connections {
        target: root.compose
        function onSendersChanged() { root.settle() }
    }

    function useReal(account) {
        const real = compose.account(account)?.address
        for (const host of compose.hosts()) {
            const state = compose.stateOf(host)
            if (state?.account === account && compose.senderOf(state)?.hosted?.pending) compose.chooseFrom(host, real)
        }
        calls.run("cancel", { account })
    }
}
