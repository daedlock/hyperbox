// HB-019 spike driver. Arguments: <card|thread|text> <messages>
// card: one WebEngineView per message card, as tall as its content; the QML reader scrolls.
// thread: one WebEngineView with every message; Chromium scrolls.
// text: Qt rich text (QTextDocument) per card; no browser.
import QtQuick
import QtQuick.Layouts
import QtWebEngine
import Hyperbox
import Hyperbox.Ui

Window {
    id: root

    readonly property string mode: Qt.application.arguments[1]
    readonly property int count: Number(Qt.application.arguments[2])
    readonly property var mails: Array.from({ length: count }, (_, i) => mail(i))
    readonly property real started: Clock.micros()
    property int sized: 0
    property real readyMs: -1

    // Frame intervals in ms while scrolling: QML frames, and the page's own frames (thread mode).
    property var frames: []
    property real lastFrame: -1
    property bool recording: false

    width: 1280
    height: 900
    visible: true
    color: Theme.canvas
    title: "hyperbox-html-spike"

    // --- Sample mail: no remote content, as Hyperbox blocks it by default. ---
    function lorem(n) {
        const s = "The airline moved the evening flight, so the car pickup moves too. Same terminal, and the gate is not posted yet. "
        return s.repeat(n)
    }
    function newsletter(i) {
        let sections = ""
        for (let s = 0; s < 8; s++)
            sections += `<tr><td style="padding:24px 32px"><h2 style="margin:0 0 8px;font-size:20px;color:#111">Story ${s + 1} of issue ${i}</h2>
<p style="margin:0 0 12px;font-size:15px;line-height:24px;color:#444">${lorem(3)}</p>
<table cellpadding="0" cellspacing="0"><tr><td style="background:#e0e7ff;border-radius:6px;padding:10px 18px">
<a href="https://example.com/${s}" style="color:#3730a3;text-decoration:none;font-weight:bold">Read more</a></td></tr></table></td></tr>`
        return `<html><body style="margin:0;background:#f4f4f5;font-family:Arial,sans-serif">
<table width="100%" cellpadding="0" cellspacing="0"><tr><td align="center">
<table width="600" cellpadding="0" cellspacing="0" style="background:#ffffff">
<tr><td style="background:#4f46e5;color:#ffffff;padding:32px;font-size:28px;font-weight:bold">Weekly digest #${i}</td></tr>
${sections}
<tr><td style="padding:24px 32px;font-size:12px;color:#888">You get this because you subscribed. Unsubscribe.</td></tr>
</table></td></tr></table></body></html>`
    }
    function personal(i) {
        return `<html><body style="margin:0;font-family:sans-serif;font-size:14px;line-height:21px;color:#222">
<p>Hi Lina,</p><p>${lorem(2)}</p><p>${lorem(1)}</p>
<blockquote style="margin:0;border-left:2px solid #ccc;padding-left:10px;color:#666"><p>${lorem(2)}</p></blockquote>
<p>Best,<br>Omar (${i})</p></body></html>`
    }
    function receipt(i) {
        let rows = ""
        for (let r = 0; r < 10; r++)
            rows += `<tr><td style="padding:6px 0;border-bottom:1px solid #eee">Item ${r + 1}</td><td align="right" style="padding:6px 0;border-bottom:1px solid #eee">$${(r * 3.5 + 2).toFixed(2)}</td></tr>`
        return `<html><body style="margin:0;font-family:Helvetica,Arial,sans-serif;font-size:14px;color:#111">
<h1 style="font-size:22px">Receipt ${i}</h1><table width="100%" cellpadding="0" cellspacing="0">${rows}
<tr><td style="padding:10px 0;font-weight:bold">Total</td><td align="right" style="padding:10px 0;font-weight:bold">$99.00</td></tr></table></body></html>`
    }
    function mail(i) {
        return [newsletter, personal, receipt][i % 3](i)
    }
    function threadHtml() {
        return "<html><body style='margin:0;background:#0b0b0e'>" + mails.map((m, i) =>
            `<section style="margin:16px 40px;border-radius:8px;overflow:hidden;background:#fff">
<div style="padding:12px 16px;font:600 13px sans-serif;background:#f4f4f5">Message ${i + 1}</div>
<iframe srcdoc="${m.replace(/&/g, "&amp;").replace(/"/g, "&quot;")}" style="width:100%;border:0" onload="this.style.height=this.contentDocument.documentElement.scrollHeight+'px'"></iframe></section>`).join("") + "</body></html>"
    }

    function bodySized() {
        sized += 1
        if (sized === count) settle.restart()
    }

    // --- Views ---
    Loader {
        id: view
        anchors.fill: parent
        sourceComponent: root.mode === "thread" ? threadView : stackView
    }

    Component {
        id: stackView
        Flickable {
            id: flick
            contentHeight: column.implicitHeight
            clip: true
            ColumnLayout {
                id: column
                width: flick.width
                spacing: 12
                Repeater {
                    model: root.mails
                    delegate: Rectangle {
                        id: card
                        required property string modelData
                        required property int index
                        Layout.fillWidth: true
                        Layout.leftMargin: 40
                        Layout.rightMargin: 40
                        Layout.topMargin: index === 0 ? 16 : 0
                        Layout.bottomMargin: index === root.count - 1 ? 16 : 0
                        implicitHeight: content.implicitHeight
                        radius: Theme.radiusMd
                        color: Theme.surfaceCard
                        clip: true
                        ColumnLayout {
                            id: content
                            anchors.fill: parent
                            spacing: 0
                            Label {
                                Layout.margins: 12
                                Layout.leftMargin: 16
                                style: Theme.text.label
                                text: "Message " + (card.index + 1)
                            }
                            Loader {
                                Layout.fillWidth: true
                                Layout.preferredHeight: item ? item.implicitHeight : 0
                                property string html: card.modelData
                                sourceComponent: root.mode === "card" ? webBody : textBody
                            }
                        }
                    }
                }
            }
        }
    }

    Component {
        id: webBody
        WebEngineView {
            property bool done: false
            // As tall as its content: the reader scrolls, not the page.
            implicitHeight: Math.max(1, contentsSize.height)
            settings.javascriptEnabled: false
            settings.autoLoadImages: false
            settings.localContentCanAccessRemoteUrls: false
            Component.onCompleted: loadHtml(parent.html, "about:blank")
            onContentsSizeChanged: if (!done && !loading && contentsSize.height > 1) {
                done = true
                root.bodySized()
            }
        }
    }

    Component {
        id: textBody
        Text {
            padding: 16
            textFormat: Text.RichText
            wrapMode: Text.Wrap
            text: parent ? parent.html : ""
            Component.onCompleted: root.bodySized()
        }
    }

    Component {
        id: threadView
        WebEngineView {
            id: page
            property bool done: false
            // JavaScript only drives the measured scroll and the iframe heights; mail bodies get none.
            settings.javascriptEnabled: true
            settings.autoLoadImages: false
            Component.onCompleted: loadHtml(root.threadHtml(), "about:blank")
            onLoadingChanged: info => {
                if (info.status === WebEngineView.LoadSucceededStatus && !done) {
                    done = true
                    root.sized = root.count - 1
                    root.bodySized()
                }
            }
        }
    }

    // --- Measurement ---
    Timer {
        id: settle // sizes keep changing for a moment after the last load
        interval: 300
        onTriggered: {
            root.readyMs = (Clock.micros() - root.started) / 1000
            console.log("SPIKE-READY " + root.readyMs.toFixed(0))
            idle.start()
        }
    }
    Timer {
        id: idle // the driver reads memory now
        interval: 2500
        onTriggered: root.scroll()
    }

    FrameAnimation {
        running: true
        onTriggered: {
            const now = Clock.micros()
            if (root.recording && root.lastFrame >= 0)
                root.frames.push((now - root.lastFrame) / 1000)
            root.lastFrame = now
        }
    }

    NumberAnimation {
        id: scrollStack
        property: "contentY"
        from: 0
        duration: 4000
    }
    Timer {
        id: finish
        interval: 4200
        onTriggered: root.report()
    }

    function scroll() {
        frames = []
        lastFrame = -1
        recording = true
        if (mode === "thread") {
            // 3000 px/s by time, and the page's own frame intervals from requestAnimationFrame.
            view.item.runJavaScript(`(() => { window.__frames = []; let t0 = performance.now(), last = t0;
                function step(t) { window.__frames.push(t - last); last = t; window.scrollTo(0, (t - t0) * 3);
                    if (t - t0 < 4000) requestAnimationFrame(step); }
                requestAnimationFrame(step); })()`)
        } else {
            const flick = view.item
            scrollStack.target = flick
            scrollStack.to = Math.max(0, Math.min(12000, flick.contentHeight - flick.height))
            scrollStack.start()
        }
        finish.start()
    }

    function report() {
        recording = false
        const out = { mode: mode, count: count, readyMs: readyMs, frames: frames, pageFrames: [] }
        if (mode === "thread") {
            view.item.runJavaScript("JSON.stringify([window.__frames, document.documentElement.scrollHeight])", r => {
                const [pageFrames, height] = JSON.parse(r)
                out.pageFrames = pageFrames.slice(1)
                out.contentHeight = height
                console.log("SPIKE " + JSON.stringify(out))
                Qt.quit()
            })
        } else {
            out.contentHeight = view.item.contentHeight
            console.log("SPIKE " + JSON.stringify(out))
            Qt.quit()
        }
    }
}
