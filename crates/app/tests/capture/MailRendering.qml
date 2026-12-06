import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui

// Capture driver for mail rendering: plain text (the demo's reply thread, every card open, and the
// contract thread, its newest open), a Gmail HTML reply that is only text, and the demo's designed
// newsletter.
//   hyperbox-capture file://$PWD/crates/app/tests/capture/MailRendering.qml out.png 1900 1200 dark
// Every body is a page of the reader (docs/adr/0015): the demo threads go through ThreadReader as
// in the app, so plain text takes the reader's plain-text page path. The Gmail document is a copy
// of what `html::document` gives for crates/app/tests/fixtures/mail/gmail-reply.html (its look,
// %LOOK%, is filled in here).
Rectangle {
    id: test

    // The capture waits for every page.
    property bool gmailMeasured: false
    property bool busy: true
    Timer {
        running: test.busy
        repeat: true
        interval: 100
        onTriggered: test.busy = !(test.gmailMeasured && [replyStack, contractStack, designedStack].every(test.pagesReady))
    }
    // Every open card of the stack has its page laid out.
    function pagesReady(stack) {
        const open = Object.keys(stack.openMessages).length
        const bodies = findAll(stack, "HtmlBody")
        return open > 0 && bodies.length === open && bodies.every(b => b.ready)
    }
    function findAll(item, type, out = []) {
        if (!item) return out
        if (item.toString().startsWith(type)) out.push(item)
        for (const child of item.children) findAll(child, type, out)
        return out
    }
    // The newest message of `reader` open: the demo's HTML and designed mail is its newest.
    function newestOpen(messages) {
        const open = {}
        if (messages.length > 0) open[messages[messages.length - 1].id] = true
        return open
    }
    function allOpen(messages) {
        const open = {}
        for (const m of messages) open[m.id] = true
        return open
    }

    color: Theme.canvas

    readonly property string gmail: "<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:; form-action 'none'; base-uri 'none'\"><meta name=\"referrer\" content=\"no-referrer\"><style>:root{%LOOK%}html{font-family:sans-serif}html{width:100vw!important;height:max-content!important;box-sizing:border-box;margin:0}body{height:auto}details.hb-quote>summary{list-style:none;cursor:pointer;display:inline-block;padding:0 8px;margin:4px 0 4px -8px;border-radius:6px;font:500 13px/28px var(--hb-font);color:inherit;text-decoration:underline}details.hb-quote>summary::-webkit-details-marker{display:none}details.hb-quote>summary::before{content:var(--hb-show)}details.hb-quote[open]>summary{display:none}html{font:var(--hb-size)/var(--hb-line) var(--hb-font);color:var(--hb-fg);color-scheme:var(--hb-scheme);background:transparent}body{margin:0;max-width:52ch}body *{color:inherit!important;background-color:transparent!important;font-family:inherit!important}blockquote{margin:0!important;padding:0 0 0 12px!important;border-left:2px solid var(--hb-quote)!important;color:var(--hb-muted)!important}.gmail_signature{color:var(--hb-subtle)!important}a,a *{color:var(--hb-link)!important}img{max-width:100%;height:auto}details.hb-quote>summary{color:var(--hb-muted)!important;text-decoration:none}details.hb-quote>summary:hover{background-color:var(--hb-hover)!important;color:var(--hb-fg)!important}</style><div dir=\"ltr\">Yes, 9 works. Here is the plan: <a href=\"https://docs.example.com/document/d/1a2b3c4d5e6f7g8h9i0j1k2l3m4n5o6p7q8r9s0t/edit?usp=sharing\">trip plan</a>.<div><br></div><div>See you Friday!</div><div><br></div><span class=\"gmail_signature_prefix\">-- </span><br><div dir=\"ltr\" class=\"gmail_signature\" data-smartmail=\"gmail_signature\"><div style=\"color:rgb(34,34,34)\">Omar Farouk<br>Example Travel</div></div></div><br><details class=\"hb-quote\"><summary></summary><div class=\"gmail_quote gmail_quote_container\"><div dir=\"ltr\" class=\"gmail_attr\">On Mon, 9 Nov 2026 at 09:41, Lina Haddad &lt;<a href=\"mailto:lina@example.com\">lina@example.com</a>&gt; wrote:<br></div><blockquote class=\"gmail_quote\" style=\"margin:0px 0px 0px 0.8ex;border-left:1px solid rgb(204,204,204);padding-left:1ex\"><div dir=\"ltr\">Is 9 good?<div><br></div><div>The gate moved to B12, and boarding starts at 8:30.</div><div>I will be at the coffee place by the gate.</div><div><br></div><div>Lina</div><div><br></div><div class=\"gmail_quote\"><div dir=\"ltr\" class=\"gmail_attr\">On Sun, 8 Nov 2026, Omar &lt;omar@example.org&gt; wrote:<br></div><blockquote class=\"gmail_quote\" style=\"margin:0px 0px 0px 0.8ex;border-left:1px solid rgb(204,204,204);padding-left:1ex\"><div dir=\"ltr\">Can you book the car?<div>For 10 please.</div></div></blockquote></div></div></blockquote></div></details>\n"

    // The demo threads by subject (crates/demo/src/mail.rs): the reply and contract threads are
    // plain text, the digest is the designed newsletter.
    ThreadListModel { id: inbox }
    ThreadReader { id: replyReader }
    ThreadReader { id: contractReader }
    ThreadReader { id: digestReader }
    readonly property var readers: ({ "Flight change for Friday": replyReader, "Contract draft v3": contractReader, "Your weekly digest": digestReader })
    Connections {
        target: inbox
        function onThreadCountChanged() {
            for (let i = 0; i < inbox.threadCount; i++) {
                const reader = test.readers[inbox.data(inbox.index(i, 0), 0x0100 + 2)]
                if (reader) reader.open(inbox.threadId(i))
            }
        }
    }

    RowLayout {
        anchors.fill: parent
        spacing: 0

        ReaderPane {
            toolbarVisible: false
            MessageStack {
                id: replyStack
                Layout.fillWidth: true
                messages: replyReader.json.length > 0 ? JSON.parse(replyReader.json).messages : []
                openMessages: test.allOpen(messages)
                reader: replyReader
            }
        }
        ReaderPane {
            toolbarVisible: false
            MessageStack {
                id: contractStack
                Layout.fillWidth: true
                messages: contractReader.json.length > 0 ? JSON.parse(contractReader.json).messages : []
                openMessages: test.newestOpen(messages)
                reader: contractReader
            }
            MessageCard {
                Layout.fillWidth: true
                from: "Omar Farouk"
                email: qsTr("to you")
                time: "09:41"
                bodyComponent: HtmlBody {
                    onMeasured: test.gmailMeasured = true
                    html: test.gmail.replace("%LOOK%", contractStack.look)
                    plain: false
                }
            }
        }
        ReaderPane {
            toolbarVisible: false
            MessageStack {
                id: designedStack
                Layout.fillWidth: true
                messages: digestReader.json.length > 0 ? JSON.parse(digestReader.json).messages : []
                openMessages: test.newestOpen(messages)
                reader: digestReader
            }
        }
    }
}
