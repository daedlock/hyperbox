import QtCore
import QtQuick
import QtQuick.Templates as T
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Captures of the signature window (Hyperbox Screens, page Signatures) on the real app in the
// demo, with fake AI tools only (`tests/qml/fake-ai/signature*`) and no network (`uploadMode`,
// `sentFixture`). Run it with a new scratch TMPDIR each time (the capture keeps its home there):
//   TMPDIR=<scratch> hyperbox-capture file://$PWD/crates/app/tests/capture/SignatureApp.qml <dir>/editor-dark-1040x700.png
// The view names are the artboard's (`out/r7`): editor, dirty, hover, focus, part, back-focus,
// links, links-new, links-words, logo, logo-up, logo-failed, save-upload, save-failed,
// colour-custom, colour-light, preview-flip, phone, html, custom, relayout, discard, first-auto,
// suggesting, looking, offer, offer-busy, info, ai-focus, ai-keys, ai-typed, ai-busy,
// ai-changed, ai-log, ai-error, ai-split, aioff, aioff-none, aioff-part.
Item {
    id: test
    readonly property bool busy: true
    readonly property var args: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))
    readonly property string out: args[2]
    readonly property var parts: String(out).split("/").pop().replace(/\.png$/, "").match(/^([\w-]+)-(dark|light)-(\d+)x(\d+)$/)
    // A view name that ends in "-reduced" runs at reduced motion (`suggesting-reduced-dark-…`).
    readonly property bool reduced: parts[1].endsWith("-reduced")
    readonly property string view: parts[1].replace(/-reduced$/, "")
    readonly property string theme: parts[2]
    readonly property int windowWidth: Number(parts[3])
    readonly property int windowHeight: Number(parts[4])
    readonly property string fakes: String(Qt.resolvedUrl("../qml/fake-ai/")).replace(/^file:\/\//, "")
    readonly property string logoFile: fakes + "signature/acme-logo.png"
    // Another logo: the window then has a change to save.
    readonly property string otherLogo: fakes + "signature/acme-logo-teal.png"
    readonly property bool aiOff: view.startsWith("aioff")
    // A new signature (no saved one) in these views.
    readonly property bool fresh: ["first-auto", "suggesting", "looking", "offer", "offer-busy", "aioff", "aioff-none"].indexOf(view) >= 0
    // An AI design first in these views (the prototype's SUGGESTED).
    readonly property bool suggested: ["ai-log", "info", "ai-focus", "ai-keys", "ai-typed", "ai-busy", "ai-changed", "ai-error", "ai-split"].indexOf(view) >= 0
    readonly property string sentBlock: "-- \nLina Haddad\nHead of Design, Acme\n+1 555 0142\nacme.example.com\nlinkedin.com/in/linahaddad"
    readonly property var sentMail: [0, 1, 2, 3].map(i => "Hi Sam,\n\nNote " + i + " about the draft.\n\nBest,\nLina\n\n" + sentBlock)

    Settings { id: look; location: AppInfo.settingsFile; category: "appearance" }
    Settings { id: ai; location: AppInfo.settingsFile; category: "ai" }
    Settings { id: sig; location: AppInfo.settingsFile; category: "signature" }
    Component.onCompleted: {
        look.setValue("mode", test.theme)
        look.setValue("theme", "hyperbox")
        look.setValue("layout", "islands")
        look.setValue("motion", test.reduced ? "reduced" : "full")
        look.sync()
        ai.setValue("enabled", !test.aiOff)
        ai.setValue("backend", "")
        ai.setValue("model", "")
        ai.sync()
        sig.setValue("aiTipHidden", false)
        sig.sync()
        mainLoader.active = true
    }
    Loader {
        id: mainLoader
        active: false
        // The window is the view's size; the sheet takes what it can of it.
        sourceComponent: Main { width: test.windowWidth; height: test.windowHeight }
    }
    readonly property var main: mainLoader.item
    readonly property var win: main?.signatureWindow ?? null
    readonly property var editor: win?.editor ?? null
    Item { id: probe; parent: test.win ? test.win.contentItem : null; readonly property var overlay: T.Overlay.overlay }
    LayoutAudit { id: audit }

    function find(item, match) {
        if (!item || !item.visible) return null
        if (match(item)) return item
        for (const child of item.children) {
            const found = find(child, match)
            if (found) return found
        }
        return null
    }
    function shell() { return find(main.contentItem, i => i.compose !== undefined && i.openGlobalMore !== undefined) }
    function named(name) { return find(win.contentItem, i => i.objectName === name) }
    function account() { return JSON.parse(MailService.accountsJson)[0] }
    function openWindow() {
        const a = account()
        main.editSignature(a.id, a.tone, a.address, "Lina Haddad")
        win.editor.uploadMode = "ok"
        win.editor.searchPath = test.fakes + (["suggesting", "offer", "offer-busy"].indexOf(test.view) >= 0 ? "signature-slow" : "signature")
        // A saved signature is made first in most views: its search never ends, so AI never starts.
        win.editor.sentFixture = test.view === "looking" || !test.fresh ? "hold"
            : test.view === "aioff-none" ? "[]" : JSON.stringify(test.sentMail)
    }
    function seed() {
        const e = editor
        e.setField("name", "Lina Haddad")
        e.setField("title", "Head of Design")
        e.setField("company", "Acme")
        e.setField("phone", "+1 555 0142")
        const urls = ["acme.example.com", "hyperbox.email/b/lina", "linkedin.com/in/linahaddad", "x.com/linahaddad", "github.com/lina"]
        urls.forEach((u, i) => { e.addLink(); e.setLink(i, u) })
        e.chooseLogo(test.logoFile)
    }
    function model() { return JSON.parse(editor.modelJson) }
    function shoot() {
        audit.run(main, probe.overlay)
        // The whole window: the app, the scrim and the sheet.
        probe.overlay.parent.grabToImage(result => {
            if (!result.saveToFile(test.out)) console.error("cannot write " + test.out)
            Qt.quit()
        })
    }

    property double mark: 0
    function since(ms) { return Date.now() - mark > ms }
    function settled() { return win.paper.settled }

    // The steps of each view after the window holds its signature.
    readonly property var viewSteps: ({
        "editor": [],
        "dirty": [{ what: "an edit", then: () => editor.setField("phone", "+1 555 0199") }],
        "hover": [{ what: "a line hovered from the list", then: () => win.inspector.hovered = "phone" }],
        "focus": [{ what: "a line focused with the keyboard", then: () => find(win.paper, i => i.pane === "role" && i.activeFocusOnTab).forceActiveFocus(Qt.TabFocusReason) }],
        "part": [{ what: "Title and company opens", then: () => win.pick("role") }],
        "back-focus": [{ what: "Title and company opens", then: () => win.pick("role") },
                       { what: "and goes back", until: () => !!named("signatureField-title"), then: () => named("signatureBack").clicked() }],
        "links": [{ what: "Links opens", then: () => win.pick("links") }],
        "links-new": [{ what: "Links opens", then: () => win.pick("links") },
                      { what: "a link is added", until: () => !!named("signatureAddLink"), then: () => named("signatureAddLink").clicked() },
                      { what: "and pasted", until: () => model().links.length === 6, then: () => editor.setLink(5, "instagram.com/lina.designs") }],
        "links-words": [{ what: "Words", then: () => { editor.removeLink(4); editor.removeLink(3); editor.setLinkStyle("words"); win.pick("links") } }],
        "logo": [{ what: "Logo opens", then: () => win.pick("logo") }],
        "logo-up": [{ what: "an upload that waits", then: () => { editor.uploadMode = "hold"; editor.chooseLogo(test.otherLogo); win.pick("logo") } }],
        "logo-failed": [{ what: "an upload that fails", then: () => { editor.uploadMode = "fail"; editor.chooseLogo(test.otherLogo); win.pick("logo") } }],
        "save-upload": [{ what: "Save while the logo uploads", then: () => { editor.uploadMode = "hold"; editor.chooseLogo(test.otherLogo); win.pick("logo") } },
                        { what: "uploading", until: () => editor.logoState === "up", then: () => named("signatureSave").clicked() }],
        "save-failed": [{ what: "an upload that fails", then: () => { editor.uploadMode = "fail"; editor.chooseLogo(test.otherLogo); win.pick("logo") } },
                        { what: "failed, then Save", until: () => editor.logoState === "failed", then: () => named("signatureSave").clicked() }],
        "colour-custom": [{ what: "a custom colour", then: () => editor.setAccent("#2f8f5b") },
                          { what: "the picker", until: () => !!named("signatureAccent-custom"), then: () => named("signatureAccent-custom").clicked() }],
        "colour-light": [{ what: "a light custom colour", then: () => editor.setAccent("#f5c542") },
                         { what: "the picker", until: () => !!named("signatureAccent-custom"), then: () => named("signatureAccent-custom").clicked() }],
        "preview-flip": [{ what: "the other paper", then: () => win.darkPaper = !win.darkPaper }],
        "phone": [{ what: "Phone", then: () => win.phone = true }],
        "html": [{ what: "HTML", then: () => win.html = true }],
        "custom": [{ what: "own HTML", then: () => editor.setCustomHtml(editor.source.replace("border-left:2px", "border-left:3px")) }],
        "relayout": [{ what: "own HTML", then: () => editor.setCustomHtml(editor.source) },
                     { what: "Use a design again", until: () => !!named("signatureDesignAgain"), then: () => named("signatureDesignAgain").clicked() }],
        "discard": [{ what: "an edit", then: () => editor.setField("phone", "+1 555 0199") },
                    { what: "Cancel", until: () => editor.dirty, then: () => named("signatureCancel").clicked() }],
        "aioff-part": [{ what: "Title and company opens", then: () => win.pick("role") }],
        "info": [{ what: "the info", then: () => find(win.aiRow, i => i.objectName === "signatureAiInfo").forceActiveFocus(Qt.TabFocusReason) }],
        "ai-focus": [{ what: "the field", then: () => win.activeBar.focusField() }],
        "ai-keys": [{ what: "the field", then: () => win.activeBar.focusField() },
                    { what: "down twice", until: () => win.activeBar.ideasOpen, then: () => win.activeBar.idea = 1 }],
        "ai-typed": [{ what: "typed", then: () => { win.activeBar.focusField(); win.activeBar.prompt = "Use a softer colour" } }],
        "ai-busy": [{ what: "a change that runs", then: () => { editor.searchPath = test.fakes + "signature-slow"; win.ask("Use a softer colour") } },
                    { what: "busy", until: () => editor.aiPhase === "changing" }],
        "ai-changed": [{ what: "a change", then: () => win.ask("Use a softer colour") },
                       { what: "changed", until: () => editor.aiLabel === "changed" && settled() }],
        "ai-log": [{ what: "a change", then: () => win.ask("Use a softer colour") },
                   { what: "changed, the log opens", until: () => editor.aiLabel === "changed" && settled(), then: () => win.showLog = true }],
        "ai-error": [{ what: "a change that fails", then: () => { editor.searchPath = test.fakes + "signature-out"; win.ask("Use a softer colour") } },
                     { what: "error", until: () => editor.aiPhase === "error" }],
        "ai-split": [{ what: "another design", then: () => { editor.searchPath = test.fakes + "signature-split"; editor.suggest() } },
                     { what: "it shows", until: () => editor.aiPhase === "idle" && JSON.parse(editor.modelJson).accent === "teal" && settled() }],
        "first-auto": [{ what: "AI suggests", until: () => editor.aiLabel === "suggested" && settled() }],
        "suggesting": [{ what: "AI writes", until: () => editor.writingFirst }],
        "looking": [{ what: "the search", until: () => win.lookingShown }],
        "offer": [{ what: "AI writes", until: () => editor.aiPhase === "suggesting", then: () => editor.stop() },
                  { what: "stopped", until: () => editor.aiPhase === "idle" && settled() }],
        "offer-busy": [{ what: "AI writes", until: () => editor.aiPhase === "suggesting", then: () => editor.stop() },
                       { what: "Suggest with AI", until: () => editor.aiPhase === "idle" && !!named("signatureSuggest"), then: () => named("signatureSuggest").clicked() },
                       { what: "busy", until: () => editor.aiPhase === "suggesting" }],
        "aioff": [{ what: "found", until: () => editor.startNote === "found" && settled() }],
        "aioff-none": [{ what: "none", until: () => editor.startNote === "none" && settled() }],
    })

    readonly property var setup: [
        { what: "the window is up", until: () => !!test.main && !!test.main.contentItem && !!test.shell() },
        { what: "the mail is there", until: () => !!test.shell().mailboxChosen, then: () => test.openWindow() },
        { what: "the signature sheet", until: () => !!test.win && test.win.opened },
    ].concat(test.fresh ? [
        { what: "a new signature" },
    ] : [
        { what: "a signature to start from", then: () => test.seed() },
        { what: "its logo", until: () => test.model().logo && test.editor.logoState === "", then: () => test.editor.setDesign("side") },
        { what: "it saves", then: () => test.editor.save(false) },
        { what: "saved", until: () => !test.editor.saving && !test.editor.dirty, then: () => test.openWindow() },
        { what: "open again", until: () => !test.editor.isNew && test.settled(), then: () => {
            test.editor.uploadMode = "ok"
            if (test.suggested) test.editor.suggest()
        } },
        { what: "AI's design", until: () => !test.suggested || (test.editor.aiLabel === "suggested" && test.settled()), then: () => { if (test.suggested) test.editor.searchPath = test.fakes + "signature" } },
    ])

    StepDriver {
        windows: test.main ? [test.main] : []
        timeout: 20000
        steps: test.setup.concat(test.viewSteps[test.view] ?? [], [
            { what: "the view", then: () => test.mark = Date.now() },
            { what: "settled", until: () => test.since(test.view === "ai-changed" ? 350 : 900), then: () => test.shoot(), layout: false },
        ])
    }
}
