import QtQuick
import Hyperbox.Ui

// The Outbox list (compose.md C12–C15, artboard Outbox), by send time: rows name the recipients
// ("To Lina Haddad"), and the time column says when it leaves, "Sending…", "Not sent" or
// "Sign in" (`waiting`: its account needs sign-in).
KeyedListModel {
    id: root
    // Composer.outboxJson: [{ id, account, subject, to, sendAt, state, reason }].
    property var items: []
    property var accounts: []
    // The ids of the accounts that need sign-in.
    property var signIn: []
    property bool active: false

    entries: active ? items.map(m => ({
        entryKey: String(m.id), outboxId: m.id, accountId: m.account,
        account: accounts.find(a => a.id === m.account)?.tone ?? 1,
        from: m.to.length ? qsTr("To %1").arg(m.to.join(", ")) : qsTr("No recipients"),
        subject: m.subject || qsTr("No subject"), snippet: "",
        time: Format.mailTime(m.sendAt),
        status: m.state === "sending" || m.state === "failed" ? m.state
            : signIn.includes(m.account) ? "waiting" : ""
    })) : []
}
