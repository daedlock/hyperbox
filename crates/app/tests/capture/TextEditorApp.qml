import QtCore
import QtQuick
import QtQuick.Templates as T
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"
import "../../../ui/tests/support/reveal.js" as Scroll

// The message text in the person's own editor, on the real window (Main.qml) in the demo, one
// state per run (artboards ExternalEditorStates and Settings2Editor):
//   PATH=<fake bin>:$PATH TERMINAL=kitty EDITOR=nvim hyperbox-capture \
//     file://$PWD/crates/app/tests/capture/TextEditorApp.qml <dir>/<state>-dark-1440x900.png 1440 900
// The reply box: menu, rich, writing, saved, done, cancelled, notfound. Settings › Advanced:
// editor-off, editor, editor-tested, editor-testfail, editor-unset, editor-error.
// The fake bin folder holds `kitty` (runs its arguments), `nvim` (its first argument says what it
// does: wait, save, done, fail; the file is its last argument) and `code` (ends at once), as
// fake-editors.sh (beside this file) makes them: `sh fake-editors.sh <dir>`.
// It runs with its own TMPDIR, so its settings do not reach the next run.
Item {
    id: test
    readonly property bool busy: true
    readonly property var args: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))
    readonly property string out: args[2]
    readonly property var parts: String(out).split("/").pop().replace(/\.png$/, "")
        .match(/^([\w-]+)-(dark|light)-(\d+)x(\d+)$/)
    readonly property string state: parts[1]
    readonly property bool settings: state.startsWith("editor")
    readonly property int windowWidth: Number(parts[3])
    readonly property int windowHeight: Number(parts[4])
    // The reply in the artboard: a bold word and a link (rich, menu, notfound), or its plain text.
    readonly property string rich: "<p>Hi Lena,</p><p>Happy to talk. <b>Thursday at 3</b> works best for me, and the <a href=\"https://example.com/brief\">site brief</a> is ready.</p>"
    readonly property string plain: "Hi Lena,\n\nHappy to talk. Thursday at 3 works best for me. I put the site brief and the mood board in our shared folder."
    readonly property var commands: ({
        editor: "nvim", "editor-tested": "nvim done", "editor-testfail": "code --wait", "editor-unset": "", "editor-error": "nvm",
        menu: "nvim", rich: "nvim", writing: "nvim wait", saved: "nvim save", done: "nvim done", cancelled: "nvim fail", notfound: "nvm"
    })

    Settings { id: look; location: AppInfo.settingsFile; category: "appearance" }
    Settings { id: advanced; location: AppInfo.settingsFile; category: "advanced" }
    Settings { id: placement; location: AppInfo.settingsFile; category: "window" }
    Component.onCompleted: {
        look.setValue("mode", test.parts[2])
        look.setValue("theme", "hyperbox")
        look.setValue("layout", "islands")
        look.setValue("motion", "full")
        advanced.setValue("textEditor", test.state !== "editor-off")
        advanced.setValue("editorCommand", test.commands[test.state] ?? "nvim")
        advanced.setValue("editorEveryMessage", false)
        placement.setValue("normalBounds", Qt.rect(0, 0, test.windowWidth, test.windowHeight))
        placement.setValue("maximized", false)
        look.sync()
        mainLoader.active = true
    }
    Loader {
        id: mainLoader
        active: false
        sourceComponent: Main { width: test.windowWidth; height: test.windowHeight }
    }
    readonly property var main: mainLoader.item
    Item { id: probe; parent: test.main ? test.main.contentItem : null; readonly property var overlay: T.Overlay.overlay }
    LayoutAudit { id: audit }
    TestEvent { id: events }

    function find(item, match) {
        if (!item || !item.visible) return null
        if (match(item)) return item
        for (const c of item.children ?? []) { const hit = find(c, match); if (hit) return hit }
        return null
    }
    function named(name) { return find(main.contentItem, i => i.objectName === name) ?? find(probe.overlay, i => i.objectName === name) }
    function shell() { return find(main.contentItem, i => i.compose !== undefined && i.openGlobalMore !== undefined) }
    function click(item) { if (item) events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1) }

    // The step that sets the state up, once the reply or the page is there.
    function setUp() {
        if (settings) {
            main.openSettingsSection(qsTr("Advanced"))
            return
        }
        const flow = shell().compose
        flow.reply(false)
    }
    function fill() {
        const flow = shell().compose
        const reply = flow.replyEditor
        reply.editor.forceActiveFocus()
        if (state === "menu" || state === "rich" || state === "notfound") {
            reply.editor.load(rich, "")
        } else {
            flow.setPlainText(reply, true)
            reply.editor.load("", plain)
        }
        reply.editor.cursorPosition = reply.editor.length
        if (state === "menu") click(named("replyMore"))
        else if (state !== "editor") flow.textEditor.requestIn(true)
    }
    // The state is on the screen.
    function ready() {
        if (state === "editor-off") return !!named("textEditorSwitch")
        if (state === "editor-tested" || state === "editor-testfail") return (named("editorStatusText")?.text ?? "").includes("closed")
        if (settings) return (named("editorStatusText")?.text ?? "") !== ""
        const flow = shell().compose
        const reply = flow.replyEditor
        const text = reply.editor.content().text
        if (state === "menu") return !!named("writeInEditorItem")
        if (state === "rich") return named("editorPlainAsk")?.opened === true
        if (state === "writing") return reply.bodyLocked
        if (state === "saved") return reply.bodyLocked && text.includes("logins")
        if (state === "done") return !reply.bodyLocked && text.endsWith("Sam")
        if (state === "cancelled") return !reply.bodyLocked && flow.toast.visible
        if (state === "notfound") return reply.noticeTone === "danger"
        return false
    }
    function test() {
        if (state === "editor-tested" || state === "editor-testfail") click(named("editorTestButton"))
    }
    // The reply box in view: the reader scrolls it up from the bottom of the thread.
    function reveal() {
        if (settings) return
        const reply = shell().compose.replyEditor
        reply.editor.forceActiveFocus()
    }

    property bool shot: false
    function shoot() {
        if (shot) return
        shot = true
        audit.run(main, probe.overlay)
        main.contentItem.grabToImage(result => {
            if (!result.saveToFile(test.out)) console.error("cannot write " + test.out)
            Qt.quit()
        })
    }
    property double mark: 0
    function since(ms) { return Date.now() - mark > ms }
    StepDriver {
        windows: test.main ? [test.main] : []
        timeout: 20000
        steps: [
            { what: "the window is up", until: () => !!test.main && !!test.main.contentItem && !!test.shell(),
              then: () => { test.main.width = test.windowWidth; test.main.height = test.windowHeight } },
            { what: "the mail is there", until: () => !!test.shell().thread, then: () => test.setUp() },
            { what: "the reply or the page", until: () => test.settings ? !!test.named("textEditorSettings") : test.shell().compose.replying,
              then: () => {
                  if (test.settings) {
                      Scroll.reveal(test.named("textEditorSettings"))
                  } else test.fill()
              } },
            { what: "the check", until: () => !test.settings || test.state === "editor-off" || (test.named("editorStatusText")?.text ?? "") !== "",
              then: () => test.test() },
            { what: "the state", until: () => test.ready(), then: () => { test.reveal(); test.mark = Date.now() } },
            { what: "settled", until: () => test.since(900), then: () => test.shoot() },
        ]
    }
}
