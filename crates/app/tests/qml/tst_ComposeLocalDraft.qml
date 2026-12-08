import QtQuick
import Hyperbox
import Hyperbox.Ui

// Run by crates/app/tests/qml.rs. A draft imported to the mail on this computer opens from an
// account that can send (the address used last, as a new message), not from the account with
// no server, which is no From choice and would refuse the send.
Item {
    id: test
    InlineReply { id: inline; visible: false }
    Toast { id: notice; parent: test }
    ComposeFlow {
        id: flow
        anchors.fill: parent
        window: null
        replyEditor: inline
        toast: notice
        outbox: []
    }
    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }

    Component.onCompleted: {
        const sending = flow.accounts[0]
        check(!!sending, "the demo has an account that sends")
        const local = { id: 9999, canSend: false, signIn: "none", address: "" }
        const all = [...flow.accounts, local]
        const draft = { account: local.id, from: "", subject: "Imported draft", kind: "new" }
        const opened = flow.withSendingAccount(draft, all)
        check(opened.account !== local.id && flow.account(opened.account) !== null,
              "the draft opens from an account that sends, got " + opened.account)
        check(opened.from !== "" && flow.senders.some(s => s.account === opened.account && s.address === opened.from),
              "the From is that account's address, got " + opened.from)
        check(opened.subject === "Imported draft", "the draft keeps its content")
        const own = { account: sending.id, from: sending.address, subject: "Mine", kind: "new" }
        check(flow.withSendingAccount(own, all) === own, "a draft of an account that sends stays as it is")
        const none = { account: -1, from: "", subject: "", kind: "new" }
        check(flow.withSendingAccount(none, all) === none, "a draft with no account stays as it is")
    }
}
