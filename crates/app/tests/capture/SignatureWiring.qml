import QtCore
import QtQuick
import QtQuick.Layouts
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// The signature outside its window (artboard Signatures): Settings › Accounts › the account's
// Signature group, and the composer's block. The signature is the prototype's (Lina Haddad, Logo
// beside, five links); its logo is the test logo as a `data:` URL, so nothing is fetched. One
// state per run, with a new scratch TMPDIR each time (the capture keeps its home there):
//   TMPDIR=<scratch> QML_XHR_ALLOW_FILE_READ=1 hyperbox-capture file://$PWD/crates/app/tests/capture/SignatureWiring.qml <dir>/<state>-dark-1280x800.png 1280 800
// state: settings | settings-none (the sent mail has a signature) | settings-none-empty (the
// account page beside the Settings list, as the artboard) | compose | compose-hover (keyboard
// focus shows the bar as hover does) | compose-reply (the demo mail, in their own 760 × 620
// window).
Item {
    id: test
    readonly property bool busy: true
    readonly property var args: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))
    readonly property var parts: String(args[2]).split("/").pop().replace(/\.png$/, "")
        .match(/^([\w-]+)-(dark|light)-(\d+)x(\d+)$/)
    readonly property string state: parts[1]
    readonly property bool composing: state.startsWith("compose")
    readonly property bool none: state.startsWith("settings-none")
    readonly property string logoFile: Qt.resolvedUrl("../qml/fake-ai/signature/acme-logo.png")
    readonly property string sentBlock: "-- \nLina Haddad\nHead of Design, Acme\n+1 555 0142"
    width: Number(parts[3])
    height: Number(parts[4])

    Settings { id: look; location: AppInfo.settingsFile; category: "appearance" }
    Settings { id: placement; location: AppInfo.settingsFile; category: "window" }
    Component.onCompleted: {
        readLogo()
        look.setValue("mode", test.parts[2])
        look.setValue("theme", "hyperbox")
        look.setValue("layout", "islands")
        placement.setValue("normalBounds", Qt.rect(0, 0, test.width, test.height))
        placement.setValue("maximized", false)
        look.sync()
        if (composing) loader.active = true
        else pageLoader.active = true
    }
    LayoutAudit { id: audit }

    // The test logo as a data: URL (QML reads the file: QML_XHR_ALLOW_FILE_READ=1).
    property string logoData: ""
    function readLogo() {
        const xhr = new XMLHttpRequest()
        xhr.open("GET", test.logoFile, false)
        xhr.responseType = "arraybuffer"
        xhr.send()
        const bytes = new Uint8Array(xhr.response)
        const abc = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
        let out = ""
        for (let i = 0; i < bytes.length; i += 3) {
            const n = (bytes[i] << 16) | ((bytes[i + 1] ?? 0) << 8) | (bytes[i + 2] ?? 0)
            out += abc[(n >> 18) & 63] + abc[(n >> 12) & 63]
                + (i + 1 < bytes.length ? abc[(n >> 6) & 63] : "=") + (i + 2 < bytes.length ? abc[n & 63] : "=")
        }
        logoData = "data:image/png;base64," + out
    }
    function stored() {
        return {
            v: 2, design: "side", accent: "indigo", linkStyle: "icons", forReplies: true, aboveQuote: true,
            fields: {
                name: "Lina Haddad", title: "Head of Design", company: "Acme", phone: "+1 555 0142",
                links: ["acme.example.com", "hyperbox.email/b/lina", "linkedin.com/in/linahaddad", "x.com/linahaddad", "github.com/lina"].map(url => ({ url })),
                logo: { url: test.logoData, width: 256, height: 256, size: "m" }
            }
        }
    }

    // Settings: the account page beside the Settings list, as the artboard.
    readonly property var account: ({
        id: 3, tone: 3, name: "Work", address: "lina@acme.example.com", provider: "generic", providerName: "",
        signIn: "password", server: "imap.acme.example.com · smtp.acme.example.com", mailHost: "imap.acme.example.com",
        sendHost: "smtp.acme.example.com", calendar: false,
        addresses: [
            { address: "lina@acme.example.com", name: "Lina Haddad", own: true,
              signature: test.none ? null : { stored: test.stored(), design: "side", text: "Lina Haddad", forNew: true, forReplies: true, aboveQuote: true } },
            { address: "press@acme.example.com", name: "", own: false, signature: null }
        ] })
    Rectangle {
        anchors.fill: parent
        color: Theme.canvas
        visible: pageLoader.active
    }
    Loader {
        id: pageLoader
        active: false
        anchors.fill: parent
        sourceComponent: RowLayout {
            spacing: 0
            readonly property alias page: page
            SettingsNav {
                Layout.fillHeight: true
                sections: [qsTr("General"), qsTr("Appearance"), qsTr("Accounts"), qsTr("Notifications"), qsTr("Privacy"), qsTr("Booking"), qsTr("AI"), qsTr("About")]
                icons: ({ [qsTr("General")]: "sliders", [qsTr("Appearance")]: "droplet", [qsTr("Accounts")]: "people", [qsTr("Notifications")]: "bell",
                          [qsTr("Privacy")]: "shield", [qsTr("Booking")]: "link", [qsTr("AI")]: "bot", [qsTr("About")]: "info" })
                current: qsTr("Accounts")
            }
            AccountPage {
                id: page
                Layout.fillWidth: true
                Layout.fillHeight: true
                account: test.account
                accounts: [test.account]
                calendars: 0
            }
        }
    }

    // Compose: the demo mail, the signature on the first account.
    Loader { id: loader; active: false; sourceComponent: Main { width: test.width; height: test.height } }
    readonly property var main: loader.item
    function find(item, match) {
        if (!item || !item.visible) return null
        if (match(item)) return item
        for (const c of item.children ?? []) { const hit = find(c, match); if (hit) return hit }
        return null
    }
    function shell() { return find(main.contentItem, i => i.compose !== undefined && i.go !== undefined) }
    function demo() { return JSON.parse(MailService.accountsJson)[0] }
    property int updates: 0
    Connections {
        target: test.main ? MailService : null
        function onAccountUpdated() { test.updates += 1 }
    }
    property double mark: 0
    property var flow: null
    property var target: null

    function save() {
        audit.run(test.target.Window.window, null)
        test.target.grabToImage(r => { r.saveToFile(test.args[2]); Qt.exit(0) })
    }

    StepDriver {
        windows: test.composing ? (test.main ? [test.main].concat(test.flow ? test.flow.windows : []) : []) : []
        timeout: 20000
        steps: test.composing ? test.composeSteps : test.settingsSteps
    }
    readonly property var settingsSteps: [
        { what: "the page is made", until: () => !!pageLoader.item,
          then: () => {
              const sending = pageLoader.item.page.sending
              if (!test.none) return
              sending.sentFixture = test.state === "settings-none" ? JSON.stringify([0, 1, 2].map(i => "Hi,\n\nNote " + i + ".\n\nBest,\nLina\n\n" + test.sentBlock)) : "[]"
              sending.sentSearch.lookForSent(test.account.id, test.account.address)
          } },
        { what: "the signature is drawn", until: () => {
              const sending = pageLoader.item.page.sending
              return test.none ? ["found", "none"].includes(sending.sentSearch.sent) : sending.signaturePreview.ready
          }, then: () => {
              // The Sending group at the top (the artboard leaves out the account's other groups).
              const page = pageLoader.item.page
              const flick = page.flickable
              const at = page.sending.mapToItem(flick.contentItem, 0, 0).y
              flick.contentY = Math.max(0, Math.min(at - 24, flick.contentHeight - flick.height))
              test.target = test
              test.mark = Date.now()
          } },
        { what: "settled", until: () => Date.now() - test.mark > 600, then: () => test.save() }
    ]
    readonly property var composeSteps: [
        { what: "the window is open", until: () => !!test.main && test.main.visible },
        { what: "the mail is there", until: () => !!test.shell() && !!test.shell().thread && JSON.parse(MailService.accountsJson).length > 0,
          then: () => {
              const a = test.demo()
              MailService.setSenderName(a.id, "Lina Haddad")
              MailService.saveSignature(a.id, a.address, JSON.stringify(test.stored()))
          } },
        { what: "saved", until: () => test.updates >= 2,
          then: () => {
              test.flow = test.shell().compose
              if (test.state === "compose-reply") test.flow.reply(false)
              else test.flow.newMessage()
          } },
        { what: "the composer is open", until: () => test.state === "compose-reply" ? test.flow.replying : test.flow.sheet.opened,
          then: () => {
              const reply = test.state === "compose-reply"
              if (reply) {
                  test.flow.replyEditor.editor.insert(0, "Thanks, Sam. Friday works for me.")
              } else {
                  test.flow.editRecipients(false, [{ name: "Sam Lee", email: "sam@example.com", invalid: false }], "to")
                  test.flow.sheet.subject = "Landing page"
                  test.flow.sheet.bodyEditor.load("<p>Hi Sam,</p><p>Here is the new draft of the landing page.</p>", "")
              }
              test.flow.popOut(test.flow.hostOf(reply))
          } },
        { what: "its window shows", until: () => test.flow.windows.length > 0 && test.flow.windows[0].visible,
          then: () => {
              const w = test.flow.windows[0]
              w.width = 760
              w.height = 620
          } },
        { what: "the signature is drawn", until: () => {
              const form = test.flow.windows[0].form
              return !!form.signatureItem && form.signatureItem.preview.ready
          }, then: () => {
              const w = test.flow.windows[0]
              if (test.state === "compose-hover") w.form.signatureItem.forceActiveFocus(Qt.TabFocusReason)
              test.target = w.contentItem
              test.mark = Date.now()
          } },
        { what: "settled", until: () => Date.now() - test.mark > 900, then: () => test.save() }
    ]
}
