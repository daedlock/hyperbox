import QtQuick
import Hyperbox
// The fidelity driver (tools/fidelity/run.py): shows one page (the out file's name with .html,
// under ../html/) in an HtmlBody with images allowed, logs the page height, the scale and the
// widest and tallest draws, then grabs. For an out file named `<page>-dump.png` it also logs the
// render tree and every draw.
Item {
    id: test
    property bool busy: true
    width: 800
    height: 6000
    readonly property string out: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))[2]
    readonly property string file: out.replace(/\/[^\/]+\/([^\/]+?)(-dump)?\.png$/, "/html/$1.html")
    ThreadReader { id: fetcher }
    Rectangle { anchors.fill: parent; color: "white" }
    HtmlBody {
        id: body
        width: 800
        images: true
        reader: fetcher
        onReadyChanged: if (ready) settle.start()
    }
    Timer { id: settle; interval: 2500; onTriggered: {
        console.log("PAGEHEIGHT " + Math.round(body.pageHeight))
        if (body.page) {
            const ops = body.page.ops().filter(o => o.op !== "unclip")
            const wide = ops.slice().sort((a, b) => (b.x + b.width) - (a.x + a.width)).slice(0, 4)
            const tall = ops.slice().sort((a, b) => b.height - a.height).slice(0, 4)
            console.log("FIT " + body.page.fitScale + " ops " + ops.length)
            for (const o of wide) console.log("WIDE " + o.op + " x=" + Math.round(o.x) + " w=" + Math.round(o.width) + " y=" + Math.round(o.y) + " h=" + Math.round(o.height) + " " + (o.text || "").slice(0, 50))
            for (const o of tall) console.log("TALL " + o.op + " x=" + Math.round(o.x) + " w=" + Math.round(o.width) + " y=" + Math.round(o.y) + " h=" + Math.round(o.height) + " " + (o.text || "").slice(0, 50))
        }
        if (body.page && test.wantTree) {
            for (const line of body.page.tree().split("\n")) if (line.length) console.log("TREE " + line)
            for (const o of body.page.ops()) console.log("OPS " + o.op + " " + Math.round(o.x) + "," + Math.round(o.y) + " " + Math.round(o.width) + "x" + Math.round(o.height) + " " + (o.op === "fill" ? o.color.toString() : "") + " " + (o.text || "").slice(0, 30))
        }
        test.busy = false } }
    readonly property bool wantTree: out.endsWith("-dump.png")
    Component.onCompleted: {
        const xhr = new XMLHttpRequest()
        xhr.open("GET", "file://" + file)
        xhr.onreadystatechange = () => { if (xhr.readyState === XMLHttpRequest.DONE) { if (xhr.responseText.length === 0) console.error("FAIL: empty " + file); body.html = xhr.responseText } }
        xhr.send()
    }
    Component.onDestruction: if (busy) console.error("FAIL: not ready " + file)
}
