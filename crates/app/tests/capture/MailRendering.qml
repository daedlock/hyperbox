import QtQuick
import QtQuick.Layouts
import QtWebEngine
import Hyperbox
import Hyperbox.Ui

// Capture driver for mail rendering (HB-083): plain text (a newsletter text part, a reply chain
// folded and open), a Gmail HTML reply that is only text, and the demo's designed newsletter.
//   hyperbox-capture file://$PWD/crates/app/tests/capture/MailRendering.qml out.png 1900 1200 dark
// The blocks and the document are copies of what `plain::blocks` and `html::document` give for
// the fixtures in crates/app/tests/fixtures/mail (the document's look, %LOOK%, is filled in here).
Rectangle {
    id: test

    // The capture waits for the web views.
    property bool gmailMeasured: false
    property bool busy: true
    Timer {
        running: test.busy
        repeat: true
        interval: 100
        onTriggered: test.busy = !(test.gmailMeasured && test.digestReady())
    }
    function digestReady() {
        const body = find(designedStack, "HtmlBody")
        return body !== null && body.ready
    }
    function find(item, type, match) {
        if (!item) return null
        if (item.toString().startsWith(type) && (!match || match(item))) return item
        for (const child of item.children) {
            const found = find(child, type, match)
            if (found) return found
        }
        return null
    }
    function message(id, from, body) {
        return { id: id, from: from, images_from: "", to_line: "to you", date: 1794333912, size: 0,
                 snippet: "", body: body, html: false, designed: false, remote_content: false,
                 attachments: [], unread: false, starred: false, loading: false }
    }

    color: Theme.canvas

    readonly property var newsletter: [{"kind": "text", "level": 0, "text": "Your weekly market update", "fold": 0}, {"kind": "text", "level": 0, "text": "<a href=\"https://click.news.example.com/?qs=4f1a9c0e7d2b4a6f8e1c3b5d7f9a2c4e6b8d0f1a3c5e7a9b\">View in browser</a>", "fold": 0}, {"kind": "text", "level": 0, "text": "Bitcoin rose 4% this week. ETH held steady, and the new staking<br>rewards start on Monday.", "fold": 0}, {"kind": "text", "level": 0, "text": "Read the full report at <a href=\"https://www.example.com/research/2026/11/weekly-market-update-week-46?utm_source=newsletter&utm_medium=email\">example.com/research/\u2026</a>", "fold": 0}, {"kind": "text", "level": 0, "text": "START TRADING<br><a href=\"https://click.news.example.com/?qs=aa11bb22cc33dd44ee55ff6677889900aabbccddeeff\">click.news.example.com/\u2026</a>", "fold": 0}, {"kind": "text", "level": 0, "text": "Fees: &nbsp;&nbsp;&nbsp;&nbsp;0.1%<br>Minimum: &nbsp;10 USD", "fold": 0}, {"kind": "text", "level": 0, "text": "Questions? Write to <a href=\"mailto:help@example.com\">help@example.com</a>", "fold": 0}, {"kind": "signature", "level": 0, "text": "-- <br>Example Exchange Ltd.<br>1 Example Street, Example City<br><a href=\"https://click.news.example.com/u?qs=0011223344556677889900aabbccddeeff\">Unsubscribe</a>", "fold": 0}]
    readonly property var reply: [{"kind": "text", "level": 0, "text": "Yes, 9 works for me. I booked the car for 10.", "fold": 0}, {"kind": "text", "level": 0, "text": "Omar", "fold": 0}, {"kind": "fold", "level": 0, "text": "", "fold": 1}, {"kind": "quote", "level": 0, "text": "On Mon, 9 Nov 2026 at 09:41, Lina Haddad &lt;<br>lina@example.com&gt; wrote:", "fold": 1}, {"kind": "quote", "level": 1, "text": "Is 9 good? The gate moved<br>to B12.<br><br>On Sun, 8 Nov 2026, Omar &lt;omar@example.org&gt; wrote:", "fold": 1}, {"kind": "quote", "level": 2, "text": "Can you book the car?<br>For 10 please.<br>Thanks!", "fold": 1}, {"kind": "quote", "level": 1, "text": "Lina", "fold": 1}]
    readonly property string gmail: "<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:; form-action 'none'; base-uri 'none'\"><meta name=\"referrer\" content=\"no-referrer\"><style>:root{%LOOK%}html{font-family:sans-serif}html{width:100vw!important;height:max-content!important;box-sizing:border-box;margin:0}body{height:auto}details.hb-quote>summary{list-style:none;cursor:pointer;display:inline-block;padding:0 8px;margin:4px 0 4px -8px;border-radius:6px;font:500 13px/28px var(--hb-font);color:inherit;text-decoration:underline}details.hb-quote>summary::-webkit-details-marker{display:none}details.hb-quote>summary::before{content:var(--hb-show)}details.hb-quote[open]>summary{display:none}html{font:var(--hb-size)/var(--hb-line) var(--hb-font);color:var(--hb-fg);color-scheme:var(--hb-scheme);background:transparent}body{margin:0;max-width:52ch}body *{color:inherit!important;background-color:transparent!important;font-family:inherit!important}blockquote{margin:0!important;padding:0 0 0 12px!important;border-left:2px solid var(--hb-quote)!important;color:var(--hb-muted)!important}.gmail_signature{color:var(--hb-subtle)!important}a,a *{color:var(--hb-link)!important}img{max-width:100%;height:auto}details.hb-quote>summary{color:var(--hb-muted)!important;text-decoration:none}details.hb-quote>summary:hover{background-color:var(--hb-hover)!important;color:var(--hb-fg)!important}</style><div dir=\"ltr\">Yes, 9 works. Here is the plan: <a href=\"https://docs.example.com/document/d/1a2b3c4d5e6f7g8h9i0j1k2l3m4n5o6p7q8r9s0t/edit?usp=sharing\">trip plan</a>.<div><br></div><div>See you Friday!</div><div><br></div><span class=\"gmail_signature_prefix\">-- </span><br><div dir=\"ltr\" class=\"gmail_signature\" data-smartmail=\"gmail_signature\"><div style=\"color:rgb(34,34,34)\">Omar Farouk<br>Example Travel</div></div></div><br><details class=\"hb-quote\"><summary></summary><div class=\"gmail_quote gmail_quote_container\"><div dir=\"ltr\" class=\"gmail_attr\">On Mon, 9 Nov 2026 at 09:41, Lina Haddad &lt;<a href=\"mailto:lina@example.com\">lina@example.com</a>&gt; wrote:<br></div><blockquote class=\"gmail_quote\" style=\"margin:0px 0px 0px 0.8ex;border-left:1px solid rgb(204,204,204);padding-left:1ex\"><div dir=\"ltr\">Is 9 good?<div><br></div><div>The gate moved to B12, and boarding starts at 8:30.</div><div>I will be at the coffee place by the gate.</div><div><br></div><div>Lina</div><div><br></div><div class=\"gmail_quote\"><div dir=\"ltr\" class=\"gmail_attr\">On Sun, 8 Nov 2026, Omar &lt;omar@example.org&gt; wrote:<br></div><blockquote class=\"gmail_quote\" style=\"margin:0px 0px 0px 0.8ex;border-left:1px solid rgb(204,204,204);padding-left:1ex\"><div dir=\"ltr\">Can you book the car?<div>For 10 please.</div></div></blockquote></div></div></blockquote></div></details>\n"

    ThreadListModel { id: inbox }
    ThreadReader { id: reader }
    Connections {
        target: inbox
        function onThreadCountChanged() {
            for (let i = 0; i < inbox.threadCount; i++)
                if (inbox.data(inbox.index(i, 0), 0x0100 + 2) === "Your weekly digest") reader.open(inbox.threadId(i))
        }
    }

    RowLayout {
        anchors.fill: parent
        spacing: 0

        ReaderPane {
            toolbarVisible: false
            MessageStack {
                Layout.fillWidth: true
                messages: [test.message(1, "Example Exchange", test.newsletter), test.message(2, "Omar Farouk", test.reply)]
                openMessages: ({ 1: true, 2: true })
            }
        }
        ReaderPane {
            toolbarVisible: false
            MessageStack {
                id: openStack
                Layout.fillWidth: true
                messages: [test.message(3, "Omar Farouk", test.reply)]
                openMessages: ({ 3: true })
                // "Show quoted text", clicked.
                Timer {
                    running: true
                    repeat: true
                    interval: 100
                    onTriggered: {
                        const show = test.find(openStack, "Button_QMLTYPE", b => b.visible)
                        if (show) {
                            show.clicked()
                            stop()
                        }
                    }
                }
            }
            MessageCard {
                Layout.fillWidth: true
                from: "Omar Farouk"
                email: qsTr("to you")
                time: "09:41"
                bodyComponent: HtmlBody {
                    onMeasured: test.gmailMeasured = true
                    html: test.gmail.replace("%LOOK%", openStack.look)
                    plain: false
                    profile: designedStack.mailProfile ? designedStack.mailProfile.instance() : null
                }
            }
        }
        ReaderPane {
            toolbarVisible: false
            MessageStack {
                id: designedStack
                Layout.fillWidth: true
                messages: reader.json.length > 0 ? JSON.parse(reader.json).messages : []
                openMessages: {
                    const open = {}
                    if (messages.length > 0) open[messages[messages.length - 1].id] = true
                    return open
                }
                reader: reader
            }
        }
    }
}
