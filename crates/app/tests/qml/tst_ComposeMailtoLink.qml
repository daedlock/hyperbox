import QtQuick
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// A mailto: link in a mail opens Hyperbox's own compose (not another mail program) with the
// link's addresses, Cc, Bcc, subject and body. The link is untrusted text: odd escapes, unknown
// or repeated fields and an empty address never throw.
Item {
    id: test
    readonly property bool busy: driver.busy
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
    function check(ok, reason) { if (!ok) console.error("FAIL: " + reason) }
    function same(a, b) { return JSON.stringify(a) === JSON.stringify(b) }

    StepDriver {
        id: driver
        interval: 50
        timeout: 4000
        steps: [
            { what: "the link's parts", then: () => {
                  test.check(test.same(flow.mailtoFields("mailto:lina@example.com"),
                                       { to: "lina@example.com", cc: "", bcc: "", subject: "", body: "" }), "an address only")
                  const f = flow.mailtoFields("MAILTO:Lina%20Haddad%20%3Clina@example.com%3E,omar@example.com?CC=sara@example.com&cc=dana@example.com&bcc=me@example.com&subject=Dinner%20Thursday%3F&body=Line%201%0D%0ALine%202&subject=ignored&x-other=1")
                  test.check(f.to === "Lina Haddad <lina@example.com>,omar@example.com", "the addresses, decoded: " + f.to)
                  test.check(f.cc === "sara@example.com, dana@example.com", "every cc, any case: " + f.cc)
                  test.check(f.bcc === "me@example.com", "bcc: " + f.bcc)
                  test.check(f.subject === "Dinner Thursday?", "the first subject: " + f.subject)
                  test.check(f.body === "Line 1\nLine 2", "the body with its line break: " + JSON.stringify(f.body))
                  const bad = flow.mailtoFields("mailto:%E0%A4%A?subject=%zz&body&=x&&__proto__=1&constructor=2")
                  test.check(bad.to === "%E0%A4%A" && bad.subject === "%zz" && bad.body === "", "a bad escape stays as written: " + JSON.stringify(bad))
                  test.check(test.same(flow.mailtoFields("mailto:"), { to: "", cc: "", bcc: "", subject: "", body: "" }), "an empty link")
                  test.check(flow.mailtoFields("mailto:" + "a".repeat(100000) + "@example.com").to.length === 100012, "a very long link")
              } },
            { what: "accounts", until: () => flow.accounts.length > 0,
              then: () => flow.newMessageFromLink("mailto:lina@example.com?cc=sara@example.com&subject=Dinner%20Thursday%3F&body=See%20you%20at%208") },
            { what: "the compose sheet opens with the link's parts", until: () => flow.sheet.opened, then: () => {
                  const state = flow.sheetState
                  test.check(state.kind === "new", "a new message")
                  test.check(test.same(state.recipients.map(r => r.field + ":" + r.email), ["to:lina@example.com", "cc:sara@example.com"]),
                             "the recipients with their fields: " + JSON.stringify(state.recipients))
                  test.check(state.ccShown && !state.bccShown, "the Cc row shows")
                  test.check(flow.sheet.subject === "Dinner Thursday?", "the subject: " + flow.sheet.subject)
                  test.check(state.text === "See you at 8", "the body: " + state.text)
                  flow.sheet.close()
              } },
            { what: "the sheet closes", until: () => !flow.sheet.visible, then: () => notice.dismiss() },
            { what: "its toast goes", until: () => !notice.visible },
        ]
    }
}
