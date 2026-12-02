import QtCore
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// The composer's formatted text in the demo mail, one state per run:
//   hyperbox-capture file://$PWD/crates/app/tests/capture/Composer.qml <dir>/<state>-dark-1440x900.png 1440 900
// state: sheet (the new message with its formatting bar) | link (Ctrl K on a selection) |
// reply (the inline reply with its bar shown) | plain (the reply in plain text mode)
Item {
    id: test
    readonly property bool busy: true
    readonly property var args: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))
    readonly property var parts: String(args[2]).split("/").pop().replace(/\.png$/, "")
        .match(/^(sheet|link|reply|plain)-(dark|light)-(\d+)x(\d+)$/)
    readonly property string state: parts[1]
    readonly property string sample: "<p>Hi Lina,</p><p style=\"-qt-paragraph-type:empty;\"><br></p>"
        + "<p>The plan for <b>Friday</b> moved. See <a href=\"https://example.com/plan\">the new plan</a> and <i>bring</i> the code <code>B12-7</code>:</p>"
        + "<ul style=\"-qt-list-indent:1;list-style-type:disc\"><li>Pack <u>light</u><ul style=\"-qt-list-indent:2;list-style-type:circle\"><li>one bag each</li></ul></li>"
        + "<li>Check in <s>at the desk</s> online</li></ul>"
        + "<ol style=\"-qt-list-indent:1;list-style-type:decimal\"><li>Taxi at 07:30</li><li>Gate at 08:15</li></ol>"
        + "<blockquote><p>The gate can change on the day. Check the app before you leave.</p></blockquote>"
        + "<p style=\"-qt-block-indent:1;\">Indented note.</p><p>Hossam</p>"
    // The reply's, short enough to show its bar and footer under the message.
    readonly property string short: "<p>Sounds good, <b>Friday</b> it is. See <a href=\"https://example.com/plan\">the plan</a>:</p>"
        + "<ul style=\"-qt-list-indent:1;list-style-type:disc\"><li>Car at <s>10:00</s> 10:30</li><li>Bring the code <code>B12-7</code></li></ul>"
        + "<blockquote><p>The gate can change on the day.</p></blockquote>"
    Settings { id: look; location: AppInfo.settingsFile; category: "appearance" }
    Settings { id: placement; location: AppInfo.settingsFile; category: "window" }
    Component.onCompleted: {
        look.setValue("mode", test.parts[2])
        look.setValue("theme", "hyperbox")
        placement.setValue("normalBounds", Qt.rect(0, 0, Number(test.parts[3]), Number(test.parts[4])))
        placement.setValue("maximized", false)
        look.sync()
        loader.active = true
    }
    Loader { id: loader; active: false; sourceComponent: Main { width: Number(test.parts[3]); height: Number(test.parts[4]) } }
    readonly property var main: loader.item
    function find(item, match) {
        if (!item || !item.visible) return null
        if (match(item)) return item
        for (const c of item.children ?? []) { const hit = find(c, match); if (hit) return hit }
        return null
    }
    function shell() { return find(main.contentItem, i => i.compose !== undefined && i.go !== undefined) }
    property double mark: 0
    StepDriver {
        windows: test.main ? [test.main] : []
        timeout: 20000
        steps: [
            { what: "the window is open", until: () => !!test.main && test.main.visible,
              then: () => {
                  // The offscreen screen is smaller than the capture: the window keeps its size.
                  test.main.width = Number(test.parts[3])
                  test.main.height = Number(test.parts[4])
              } },
            { what: "the mail is there", until: () => !!test.shell() && !!test.shell().thread,
              then: () => {
                  const flow = test.shell().compose
                  if (test.state === "sheet" || test.state === "link") flow.newMessage()
                  else flow.reply(false)
              } },
            { what: "the composer is open", until: () => {
                  const flow = test.shell().compose
                  return test.state === "sheet" || test.state === "link" ? flow.sheet.opened : flow.replying
              }, then: () => {
                  const flow = test.shell().compose
                  if (test.state === "sheet" || test.state === "link") {
                      flow.editRecipients(false, [{ name: "Lina Haddad", email: "lina@example.com", invalid: false }], "to")
                      flow.sheet.subject = "Friday plan"
                      const editor = flow.sheet.bodyEditor
                      editor.forceActiveFocus()
                      editor.load(test.sample, "")
                      // "Friday": the bar shows Bold on.
                      const at = editor.content().text.indexOf("Friday")
                      editor.select(at, at + 6)
                      if (test.state === "link") editor.editLink()
                  } else {
                      const reply = flow.replyEditor
                      reply.formatBarShown = test.state === "reply"
                      if (test.state === "plain") flow.setPlainText(reply, true)
                      const editor = reply.editor
                      editor.forceActiveFocus()
                      if (test.state === "reply") editor.load(test.short, "")
                      else editor.load("", "Sounds good, Friday it is. See the plan <https://example.com/plan>:\n- Car at 10:30\n- Bring the code B12-7\n> The gate can change on the day.")
                      editor.cursorPosition = 12
                  }
                  test.mark = Date.now()
              } },
            { what: "settled", until: () => Date.now() - test.mark > 900,
              then: () => test.main.contentItem.grabToImage(r => { r.saveToFile(test.args[2]); Qt.quit() }) }
        ]
    }
}
